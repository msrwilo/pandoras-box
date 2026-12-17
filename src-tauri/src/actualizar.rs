// Actualización automática desde GitHub (msrwilo/pandoras-box, rama main). Hace lo que hacía lib/actualizar.js, en dos partes:
//
//  1. La interfaz (`public/` y `docs/GUIA.md`): pregunta a GitHub cuál es el último commit; si es distinto del instalado,
//     compara archivo por archivo con la huella de git y baja solo lo que cambió a datos/actualizacion/pendiente. Cada
//     archivo se verifica con su huella. Si algo falla, no se instala nada.
//  2. El programa (`pandora.exe`): si la versión de `src-tauri/Cargo.toml` en GitHub es mayor que la de este programa, se baja
//     el `pandora.exe` del release `v<versión>` (verificado con su sha256). Si ese release aún no existe, avisa que hay que
//     descargar el zip.
//
// Al arrancar, antes de abrir nada, se instala lo pendiente. Lo que se reemplaza queda en datos/actualizacion/respaldo y lo que
// se quita va a datos/actualizacion/papelera (no se borra). Si cambió el programa, el viejo se queda junto al nuevo como
// `pandora.exe.anterior` y vigila: si el nuevo se cierra sin llegar a mostrar la interfaz, regresa solo a la versión anterior y no
// vuelve a intentar ese commit. Nunca toca la carpeta datos (favoritos, ajustes, estadísticas, logos, marcas).
//
// Mientras `main` sea la versión de Electron (no trae `src-tauri/src/actualizar.rs`), no se instala nada desde ahí.
use crate::datos::{self, Rutas};
use serde_json::{json, Map, Value};
use sha1::Digest;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const REPO: &str = "msrwilo/pandoras-box";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAMA: &str = "pandora.exe";
/// Lo que trae la versión de Rust en GitHub (sin esto no se instala nada: sería quedarse sin actualizador).
const SENAL: &str = "src-tauri/src/actualizar.rs";

/// La rama que se sigue. `PANDORA_RAMA` solo para pruebas.
fn rama() -> String { std::env::var("PANDORA_RAMA").ok().filter(|r| !r.is_empty()).unwrap_or_else(|| "main".into()) }

/// Lo que forma parte de la instalación de Rust: la interfaz y la guía. Todo lo demás (código de Electron, de Rust,
/// pruebas, documentos) no se instala.
pub fn incluido(p: &str) -> bool { p.starts_with("public/") || p == "docs/GUIA.md" }

/// La huella de git de un archivo (sha1 de `blob <tamaño>\0` + contenido).
pub fn huella(buf: &[u8]) -> String {
    let mut h = sha1::Sha1::new();
    h.update(format!("blob {}\0", buf.len()).as_bytes());
    h.update(buf);
    hex(&h.finalize())
}
fn sha256(buf: &[u8]) -> String { hex(&sha2::Sha256::digest(buf)) }
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// `1.6.10` > `1.6.9`: compara número por número.
pub fn mayor(a: &str, b: &str) -> bool {
    let n = |v: &str| v.trim_start_matches(|c: char| !c.is_ascii_digit()).split(['.', '-', '+']).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (x, y) = (n(a), n(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q { return p > q; }
    }
    false
}

/// La versión del `[package]` de un Cargo.toml.
pub fn version_de_cargo(texto: &str) -> Option<String> {
    let mut en_package = false;
    for l in texto.lines() {
        let l = l.trim();
        if l.starts_with('[') { en_package = l == "[package]"; continue; }
        if en_package {
            if let Some(v) = l.strip_prefix("version").map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
                return Some(v.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn leer(p: &Path) -> Option<Value> { datos::leer_json(p) }
fn escribir(p: &Path, v: &Value) {
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = datos::escribir_json(p, v, 2);
}
fn lista(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn texto(v: &Value, k: &str) -> String { v.get(k).and_then(Value::as_str).unwrap_or("").to_string() }
fn ahora() -> String { chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string() }

/// Mover sin borrar; si el destino está en otra unidad, copiar y luego quitar el original.
fn mover(de: &Path, a: &Path) -> std::io::Result<()> {
    if let Some(d) = a.parent() { std::fs::create_dir_all(d)?; }
    if std::fs::rename(de, a).is_ok() { return Ok(()); }
    std::fs::copy(de, a)?;
    std::fs::remove_file(de)
}
/// Copia atómica: primero a `.nuevo` y luego se renombra encima.
fn poner(de: &Path, a: &Path) -> std::io::Result<()> {
    if let Some(d) = a.parent() { std::fs::create_dir_all(d)?; }
    let tmp = PathBuf::from(format!("{}.nuevo", a.to_string_lossy()));
    std::fs::copy(de, &tmp)?;
    std::fs::rename(&tmp, a)
}
fn junto(p: &Path, sufijo: &str) -> PathBuf { PathBuf::from(format!("{}{sufijo}", p.to_string_lossy())) }

/// La ruta del programa instalado. Si quien pregunta es el programa viejo que vigila (`pandora.exe.anterior`), la de al lado.
pub fn ruta_del_programa() -> PathBuf {
    let p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from(PROGRAMA));
    let s = p.to_string_lossy().into_owned();
    match s.strip_suffix(".anterior") { Some(b) => PathBuf::from(b), None => p }
}

/// Lo que trae la versión de Electron junto a su Pandora.exe (y la de Rust ya no usa).
const RESTOS_ELECTRON: [&str; 19] = ["resources", "locales", "LICENSES.chromium.html", "chrome_100_percent.pak", "chrome_200_percent.pak",
    "d3dcompiler_47.dll", "dxcompiler.dll", "dxil.dll", "ffmpeg.dll", "icudtl.dat", "libEGL.dll", "libGLESv2.dll", "resources.pak",
    "snapshot_blob.bin", "v8_context_snapshot.bin", "version", "vk_swiftshader.dll", "vk_swiftshader_icd.json", "vulkan-1.dll"];

pub struct Actualizador {
    /// Carpeta del programa (ahí están `public/` y `docs/`).
    app: PathBuf,
    /// `pandora.exe` que se reemplaza.
    programa: PathBuf,
    base: PathBuf,
    rutas: Rutas,
    ocupado: AtomicBool,
}

/// Lo que pasó al arrancar.
pub enum Arranque {
    /// Sigue normal; `n` archivos instalados (0 si no había nada).
    Seguir(usize),
    /// Este proceso ya lanzó otro (programa nuevo o vuelta atrás) y debe terminar.
    Salir,
}

impl Actualizador {
    pub fn nuevo(rutas: &Rutas) -> Self { Self::con(rutas, ruta_del_programa()) }
    pub fn con(rutas: &Rutas, programa: PathBuf) -> Self {
        Actualizador { app: rutas.app.clone(), programa, base: rutas.datos.join("actualizacion"), rutas: rutas.clone(), ocupado: AtomicBool::new(false) }
    }
    fn log(&self, m: &str) { datos::registrar(&self.rutas, m) }
    fn f_estado(&self) -> PathBuf { self.base.join("estado.json") }
    fn pend(&self) -> PathBuf { self.base.join("pendiente") }
    fn resp(&self) -> PathBuf { self.base.join("respaldo") }
    fn papelera(&self) -> PathBuf { self.base.join("papelera") }
    fn estado(&self) -> Map<String, Value> { match leer(&self.f_estado()) { Some(Value::Object(m)) => m, _ => Map::new() } }
    fn guardar(&self, m: Map<String, Value>) { escribir(&self.f_estado(), &Value::Object(m)) }
    fn huella_local(&self, rel: &str) -> Option<String> { std::fs::read(self.app.join(rel)).ok().map(|b| huella(&b)) }

    pub fn hay_pendiente(&self) -> bool { self.pend().join("manifiesto.json").exists() }
    pub fn version(&self) -> Value {
        let s = self.estado();
        json!({ "app": VERSION, "motor": "rust", "sha": s.get("sha").cloned().unwrap_or(Value::Null), "instalada": s.get("instalada").cloned().unwrap_or(Value::Null) })
    }

    /// Devuelve `{ estado: 'al-dia' | 'lista' | 'requiere-zip' | 'error' | 'ocupado', ... }`, como Node.
    pub fn buscar(&self) -> Value {
        if self.ocupado.swap(true, Ordering::SeqCst) { return json!({ "estado": "ocupado" }); }
        let r = self.buscar_dentro().unwrap_or_else(|e| {
            self.log(&format!("Actualización: no se pudo revisar ({e})"));
            json!({ "estado": "error", "error": e })
        });
        self.ocupado.store(false, Ordering::SeqCst);
        r
    }

    fn buscar_dentro(&self) -> Result<Value, String> {
        let mut st = self.estado();
        let rama = rama();
        let api = format!("https://api.github.com/repos/{REPO}");
        let raw = format!("https://raw.githubusercontent.com/{REPO}");
        let sha = String::from_utf8_lossy(&pedir(&format!("{api}/commits/{rama}"), "application/vnd.github.sha")?).trim().to_string();
        if sha.len() != 40 || !sha.chars().all(|c| c.is_ascii_hexdigit()) { return Err("respuesta rara de GitHub".into()); }
        if let Some(p) = leer(&self.pend().join("manifiesto.json")) {
            if texto(&p, "sha") == sha { return Ok(json!({ "estado": "lista", "sha": sha, "cambios": cambios(&p) })); }
        }
        if texto(&Value::Object(st.clone()), "sha") == sha { return Ok(json!({ "estado": "al-dia", "sha": sha })); }
        if st.get("fallida").and_then(Value::as_str) == Some(sha.as_str()) {
            return Ok(json!({ "estado": "al-dia", "sha": sha, "nota": "ese commit falló al arrancar; se espera uno nuevo" }));
        }

        let arbol: Value = serde_json::from_slice(&pedir(&format!("{api}/git/trees/{sha}?recursive=1"), "application/vnd.github+json")?).map_err(|e| e.to_string())?;
        if arbol.get("truncated").and_then(Value::as_bool) == Some(true) { return Err("el repositorio es demasiado grande para compararlo".into()); }
        let todos: Vec<(String, String)> = arbol.get("tree").and_then(Value::as_array).map(|a| a.iter()
            .filter(|t| t.get("type").and_then(Value::as_str) == Some("blob"))
            .map(|t| (texto(t, "path"), texto(t, "sha"))).collect()).unwrap_or_default();
        // Seguro: solo se instala desde una versión de Rust (la de Electron no trae este actualizador).
        if !todos.iter().any(|(p, _)| p == SENAL) {
            if st.get("noRust").and_then(Value::as_str) != Some(sha.as_str()) {
                self.log(&format!("Actualización: {} de {rama} es la versión de Electron (no trae {SENAL}); no se instala.", &sha[..7]));
                st.insert("noRust".into(), json!(sha));
                self.guardar(st);
            }
            return Ok(json!({ "estado": "al-dia", "sha": sha, "nota": "la versión de GitHub no es la de Rust" }));
        }

        // ¿Cambió el programa? Se compara la versión de src-tauri/Cargo.toml.
        let mut exe: Option<Value> = None;
        let mut buf_exe: Option<Vec<u8>> = None;
        let cargo = String::from_utf8_lossy(&pedir(&format!("{raw}/{sha}/src-tauri/Cargo.toml"), "*/*")?).into_owned();
        let remota = version_de_cargo(&cargo).ok_or("src-tauri/Cargo.toml sin versión")?;
        if mayor(&remota, VERSION) {
            match self.bajar_programa(&api, &remota)? {
                Some((b, info)) => { buf_exe = Some(b); exe = Some(info); }
                None => {
                    let motivo = format!("cambia el programa ({VERSION} → {remota}) y su {PROGRAMA} aún no está en los releases de GitHub");
                    if st.get("avisado").and_then(Value::as_str) != Some(sha.as_str()) {
                        self.log(&format!("Actualización: {} no se instala sola porque {motivo}. Descarga el zip nuevo.", &sha[..7]));
                        st.insert("avisado".into(), json!(sha));
                        self.guardar(st);
                    }
                    return Ok(json!({ "estado": "requiere-zip", "sha": sha, "motivo": motivo }));
                }
            }
        }

        let archivos: Vec<&(String, String)> = todos.iter().filter(|(p, _)| incluido(p)).collect();
        let cambia: Vec<&(String, String)> = archivos.iter().copied().filter(|(p, h)| self.huella_local(p).as_deref() != Some(h.as_str())).collect();
        let nuevos: std::collections::HashSet<&str> = archivos.iter().map(|(p, _)| p.as_str()).collect();
        let quita: Vec<String> = lista(&Value::Object(st.clone()), "archivos").into_iter()
            .filter(|p| !nuevos.contains(p.as_str()) && self.app.join(p).exists()).collect();
        let lista_nuevos: Vec<&str> = archivos.iter().map(|(p, _)| p.as_str()).collect();

        if cambia.is_empty() && quita.is_empty() && exe.is_none() {
            st.insert("sha".into(), json!(sha));
            st.insert("archivos".into(), json!(lista_nuevos));
            st.insert("revisada".into(), json!(ahora()));
            self.guardar(st);
            return Ok(json!({ "estado": "al-dia", "sha": sha }));
        }
        // Descarga a una carpeta aparte; solo cuando todo llegó bien queda como pendiente.
        let tmp = junto(&self.pend(), ".descargando");
        let _ = std::fs::remove_dir_all(&tmp);
        for (p, h) in &cambia {
            let url = format!("{raw}/{sha}/{}", p.split('/').map(crate::medios::codificar).collect::<Vec<_>>().join("/"));
            let b = pedir(&url, "*/*")?;
            if huella(&b) != *h { return Err(format!("{p} llegó dañado")); }
            let d = tmp.join(p);
            if let Some(x) = d.parent() { std::fs::create_dir_all(x).map_err(|e| e.to_string())?; }
            std::fs::write(&d, b).map_err(|e| e.to_string())?;
        }
        if let Some(b) = &buf_exe {
            std::fs::create_dir_all(tmp.join("programa")).map_err(|e| e.to_string())?;
            std::fs::write(tmp.join("programa").join(PROGRAMA), b).map_err(|e| e.to_string())?;
        }
        let man = json!({
            "sha": sha, "anterior": st.get("sha").cloned().unwrap_or(Value::Null),
            "cambia": cambia.iter().map(|(p, _)| p).collect::<Vec<_>>(), "quita": quita, "archivos": lista_nuevos,
            "exe": exe.clone().unwrap_or(Value::Null), "descargada": ahora(),
        });
        escribir(&tmp.join("manifiesto.json"), &man);
        let _ = std::fs::remove_dir_all(self.pend());
        std::fs::rename(&tmp, self.pend()).map_err(|e| e.to_string())?;
        let n = cambios(&man);
        self.log(&format!("Actualización: descargada {} ({} archivos cambian{}{}). Se instala al reiniciar Pandora.",
            &sha[..7], cambia.len(), if quita.is_empty() { String::new() } else { format!(", {} se quitan", quita.len()) },
            if exe.is_some() { format!(", programa {VERSION} → {remota}") } else { String::new() }));
        Ok(json!({ "estado": "lista", "sha": sha, "cambios": n }))
    }

    /// Baja `pandora.exe` del release `v<versión>`. `None` si el release o el archivo aún no existen.
    fn bajar_programa(&self, api: &str, version: &str) -> Result<Option<(Vec<u8>, Value)>, String> {
        let rel = match pedir(&format!("{api}/releases/tags/v{version}"), "application/vnd.github+json") {
            Ok(b) => serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())?,
            Err(e) if e.starts_with("GitHub respondió 404") => return Ok(None),
            Err(e) => return Err(e),
        };
        // Los releases de prueba no se instalan solos (PANDORA_PRERELEASE=1 solo para probarlos).
        if rel.get("prerelease").and_then(Value::as_bool) == Some(true) && std::env::var_os("PANDORA_PRERELEASE").is_none() { return Ok(None); }
        let Some(a) = rel.get("assets").and_then(Value::as_array).and_then(|a| a.iter().find(|x| texto(x, "name").eq_ignore_ascii_case(PROGRAMA))) else { return Ok(None) };
        let b = pedir(&texto(a, "browser_download_url"), "application/octet-stream")?;
        if let Some(t) = a.get("size").and_then(Value::as_u64) { if t != b.len() as u64 { return Err(format!("{PROGRAMA} llegó incompleto")); } }
        let suma = sha256(&b);
        if let Some(d) = a.get("digest").and_then(Value::as_str).and_then(|d| d.strip_prefix("sha256:")) {
            if !d.eq_ignore_ascii_case(&suma) { return Err(format!("{PROGRAMA} llegó dañado")); }
        }
        if !b.starts_with(b"MZ") || b.len() < 1_000_000 { return Err(format!("{PROGRAMA} del release no parece un programa")); }
        Ok(Some((b, json!({ "version": version, "sha256": suma }))))
    }

    /// Al arrancar, antes de abrir la ventana: revisa la prueba de un programa nuevo e instala lo pendiente.
    pub fn al_arrancar(&self) -> Arranque {
        let mut st = self.estado();
        // ¿El programa nuevo ya había arrancado una vez sin llegar a mostrar la interfaz? Entonces no sirve: se regresa.
        if let Some(p) = st.get("probando").cloned() {
            // Si la primera Pandora a prueba sigue abierta, esta es solo una segunda apertura (doble clic): no cuenta
            // como fallo. La instancia única la manda al frente y esta termina sola.
            let ahora = chrono::Utc::now().timestamp();
            let otra_viva = p.get("pid").and_then(Value::as_u64).map(|pid| pid as u32)
                .filter(|&pid| pid != std::process::id() && ahora - p.get("desde").and_then(Value::as_i64).unwrap_or(0) < 600)
                .is_some_and(crate::ventanas::vivo);
            if otra_viva { return Arranque::Seguir(0); }
            if p.get("intentos").and_then(Value::as_u64).unwrap_or(0) >= 1 {
                if self.revertir() { relanzar(&self.programa); return Arranque::Salir; }
                st.remove("probando");
            } else {
                st.insert("probando".into(), json!({ "sha": texto(&p, "sha"), "intentos": 1, "pid": std::process::id(), "desde": ahora }));
            }
            self.guardar(st);
        } else {
            self.limpiar_programas_viejos();
        }
        if !self.hay_pendiente() { return Arranque::Seguir(0); }
        let (n, exe) = self.instalar_pendiente();
        if exe { self.vigilar_programa_nuevo(); return Arranque::Salir; }
        Arranque::Seguir(n)
    }

    /// Lo que quedó de una actualización del programa ya confirmada (`.anterior`, `.fallida`) va a la papelera.
    fn limpiar_programas_viejos(&self) {
        self.terminar_mudanza();
        for suf in [".anterior", ".fallida"] {
            let p = junto(&self.programa, suf);
            if p.exists() {
                let dest = self.papelera().join(format!("programa-{}{suf}", chrono::Local::now().format("%Y%m%d-%H%M%S"))).join(PROGRAMA);
                if mover(&p, &dest).is_err() { let _ = std::fs::remove_dir_all(dest.parent().unwrap_or(&dest)); }
            }
        }
    }

    /// Después de mudarse desde Electron (lib/migrar.js) y de arrancar bien: los archivos de Electron que quedaron junto al
    /// programa van a datos/actualizacion/papelera/electron-<fecha> (no se borran; ya no hacen falta).
    fn terminar_mudanza(&self) {
        let mut st = self.estado();
        let Some(m) = st.remove("migracion") else { return };
        let dir = self.programa.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut movidos = 0;
        if dir.join("resources").join("app").join("main.js").exists() {
            let dest = self.papelera().join(format!("electron-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
            for n in RESTOS_ELECTRON {
                let p = dir.join(n);
                if p.exists() && std::fs::create_dir_all(&dest).is_ok() && std::fs::rename(&p, dest.join(n)).is_ok() { movidos += 1; }
            }
        }
        st.insert("migrada".into(), json!({ "desde": "electron", "version": m.get("version").cloned().unwrap_or(Value::Null), "fecha": ahora() }));
        self.guardar(st);
        let viejo = self.base.join("estado-electron.json");
        if viejo.exists() { let _ = mover(&viejo, &self.papelera().join(format!("electron-estado-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")))); }
        self.log(&format!("Mudanza desde Electron terminada: {movidos} archivos y carpetas de Electron a datos/actualizacion/papelera."));
    }

    /// Instala lo pendiente. Devuelve cuántos archivos tocó y si cambió el programa.
    pub fn instalar_pendiente(&self) -> (usize, bool) {
        let Some(man) = leer(&self.pend().join("manifiesto.json")) else { return (0, false) };
        match self.instalar(&man) {
            Ok(r) => r,
            Err(e) => {
                self.log(&format!("Actualización: no se pudo instalar ({e}); se regresa a la versión anterior."));
                self.revertir();
                (0, false)
            }
        }
    }

    fn instalar(&self, man: &Value) -> std::io::Result<(usize, bool)> {
        let sha = texto(man, "sha");
        let (cambia, quita) = (lista(man, "cambia"), lista(man, "quita"));
        let exe = man.get("exe").is_some_and(Value::is_object) && self.pend().join("programa").join(PROGRAMA).exists();
        let _ = std::fs::remove_dir_all(self.resp());
        let mut sin_original = Vec::new();
        for rel in cambia.iter().chain(&quita) {
            let dst = self.app.join(rel);
            if dst.exists() {
                let r = self.resp().join(rel);
                if let Some(d) = r.parent() { std::fs::create_dir_all(d)?; }
                std::fs::copy(&dst, r)?;
            } else { sin_original.push(rel.clone()); }
        }
        let mut m = man.as_object().cloned().unwrap_or_default();
        m.insert("sinOriginal".into(), json!(sin_original));
        m.insert("programa".into(), json!(if exe { self.programa.to_string_lossy().into_owned() } else { String::new() }));
        escribir(&self.resp().join("manifiesto.json"), &Value::Object(m));
        for rel in &cambia { poner(&self.pend().join(rel), &self.app.join(rel))?; }
        let corto = &sha[..sha.len().min(7)];
        for rel in &quita { mover(&self.app.join(rel), &self.papelera().join(corto).join(rel))?; }
        if exe {
            // El programa que corre se puede renombrar (no borrar): queda como `.anterior` para regresar si el nuevo no arranca.
            let ant = junto(&self.programa, ".anterior");
            if ant.exists() { mover(&ant, &self.papelera().join(format!("{corto}-anterior")).join(PROGRAMA))?; }
            std::fs::rename(&self.programa, &ant)?;
            if let Err(e) = poner(&self.pend().join("programa").join(PROGRAMA), &self.programa) { let _ = std::fs::rename(&ant, &self.programa); return Err(e); }
        }
        let st = self.estado();
        let mut nuevo = Map::new();
        nuevo.insert("sha".into(), json!(sha));
        nuevo.insert("anterior".into(), man.get("anterior").cloned().unwrap_or(Value::Null));
        nuevo.insert("archivos".into(), man.get("archivos").cloned().unwrap_or(json!([])));
        nuevo.insert("instalada".into(), json!(ahora()));
        if let Some(f) = st.get("fallida") { nuevo.insert("fallida".into(), f.clone()); }
        if exe { nuevo.insert("probando".into(), json!({ "sha": sha, "intentos": 0 })); }
        self.guardar(nuevo);
        let _ = std::fs::remove_dir_all(self.pend());
        let n = cambia.len() + quita.len() + usize::from(exe);
        let v = man.get("exe").map(|e| texto(e, "version")).unwrap_or_default();
        self.log(&format!("Actualización: instalada {corto} ({n} archivos{}).", if exe { format!("; programa {VERSION} → {v}, se reinicia") } else { String::new() }));
        Ok((n, exe))
    }

    /// Regresa a lo que había antes de la última instalación y marca ese commit como fallido.
    pub fn revertir(&self) -> bool {
        let Some(man) = leer(&self.resp().join("manifiesto.json")) else { return false };
        let sha = texto(&man, "sha");
        let corto = &sha[..sha.len().min(7)];
        for rel in lista(&man, "cambia").iter().chain(&lista(&man, "quita")) {
            let r = self.resp().join(rel);
            if r.exists() { let _ = poner(&r, &self.app.join(rel)); }
        }
        for rel in lista(&man, "sinOriginal") {
            let p = self.app.join(&rel);
            if p.exists() { let _ = mover(&p, &self.papelera().join(format!("{corto}-fallida")).join(&rel)); }
        }
        let programa = texto(&man, "programa");
        if !programa.is_empty() {
            let p = PathBuf::from(&programa);
            let ant = junto(&p, ".anterior");
            if ant.exists() {
                // El nuevo puede estar corriendo: se renombra al lado (siempre se puede) y luego se va a la papelera.
                let fallida = junto(&p, ".fallida");
                if fallida.exists() { let _ = mover(&fallida, &self.papelera().join(format!("{corto}-fallida-previa")).join(PROGRAMA)); }
                let _ = std::fs::rename(&p, &fallida);
                let _ = std::fs::rename(&ant, &p);
            }
        }
        let mut st = self.estado();
        st.insert("sha".into(), man.get("anterior").cloned().unwrap_or(Value::Null));
        st.insert("fallida".into(), json!(sha));
        st.remove("probando");
        self.guardar(st);
        let _ = std::fs::remove_dir_all(self.pend());
        self.log(&format!("Actualización: {corto} no arrancó; se regresó a la versión anterior."));
        true
    }

    /// La interfaz ya se ve: el programa nuevo sirve.
    pub fn confirmar(&self) {
        let mut st = self.estado();
        if st.remove("probando").is_some() {
            self.guardar(st);
            self.log(&format!("Actualización: el programa {VERSION} arrancó bien."));
        }
    }

    /// El programa viejo (ya renombrado a `.anterior`) abre el nuevo y lo vigila hasta que muestra la interfaz. Si el nuevo se
    /// cierra antes, regresa a la versión anterior y la abre.
    fn vigilar_programa_nuevo(&self) {
        // Sin `--esperar`: este proceso no tiene la instancia única (nunca abrió ventana), así que el nuevo no tiene que esperarlo.
        let hijo = match std::process::Command::new(&self.programa).spawn() {
            Ok(h) => h,
            Err(e) => {
                self.log(&format!("Actualización: el programa nuevo no abrió ({e}); se regresa a la versión anterior."));
                if self.revertir() { relanzar(&self.programa); }
                return;
            }
        };
        let mut hijo = hijo;
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_millis(500));
            if !self.estado().contains_key("probando") { return; }
            if let Ok(Some(_)) = hijo.try_wait() {
                std::thread::sleep(Duration::from_millis(500));
                if !self.estado().contains_key("probando") { return; }
                if self.revertir() { relanzar(&self.programa); }
                return;
            }
        }
    }
}

fn cambios(man: &Value) -> usize { lista(man, "cambia").len() + lista(man, "quita").len() + usize::from(man.get("exe").is_some_and(Value::is_object)) }

/// Abre otra vez Pandora; la nueva espera a que esta termine (por la instancia única).
pub fn relanzar(programa: &Path) {
    let _ = std::process::Command::new(programa).arg("--esperar").arg(std::process::id().to_string()).spawn();
}

/// `--esperar <pid>`: espera (hasta 15 s) a que termine la Pandora que se reinicia.
pub fn esperar_a(pid: u32) {
    let t0 = Instant::now();
    while crate::ventanas::vivo(pid) && t0.elapsed() < Duration::from_secs(15) { std::thread::sleep(Duration::from_millis(100)); }
}

fn agente() -> &'static ureq::Agent {
    static A: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    A.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
        ureq::Agent::new_with_config(ureq::Agent::config_builder().tls_config(tls).user_agent("PandorasBox-actualizador")
            .timeout_global(Some(Duration::from_secs(120))).max_redirects(5).build())
    })
}

fn pedir(url: &str, acepta: &str) -> Result<Vec<u8>, String> {
    let corto = url.split_once("://").and_then(|(_, r)| r.split_once('/')).map(|(_, p)| format!("/{p}")).unwrap_or_default();
    let mut r = agente().get(url).header("Accept", acepta).call().map_err(|e| match e {
        ureq::Error::StatusCode(c) => format!("GitHub respondió {c} en {corto}"),
        otro => otro.to_string(),
    })?;
    r.body_mut().with_config().limit(200_000_000).read_to_vec().map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_se_instala_la_interfaz_nunca_datos_ni_codigo() {
        for p in ["public/app.js", "public/themes/cubo/theme.css", "docs/GUIA.md"] { assert!(incluido(p), "{p}"); }
        for p in ["main.js", "server.js", "lib/launch.js", "src-tauri/src/main.rs", "src-tauri/Cargo.toml", "datos/ajustes.json",
                  "docs/capturas/a.png", "test/pandora.test.js", "README.md", "LICENSE", "config.json", "package.json"] {
            assert!(!incluido(p), "{p}");
        }
    }

    #[test]
    fn huellas_y_versiones() {
        assert_eq!(huella(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
        assert!(mayor("1.6.10", "1.6.9") && mayor("1.7.0", "1.6.3") && !mayor("1.6.3", "1.6.3") && !mayor("1.6.2", "1.6.3"));
        assert_eq!(version_de_cargo("[package]\nname = \"pandora\"\nversion = \"1.7.0\"\n[dependencies]\nversion = \"9\""), Some("1.7.0".into()));
        assert_eq!(version_de_cargo("[dependencies]\nversion = \"9\""), None);
    }

    #[test]
    fn instalar_y_regresar_programa_y_archivos() {
        let tmp = std::env::temp_dir().join(format!("pandora-act-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let app = tmp.join("app");
        let rutas = Rutas { app: app.clone(), datos: app.join("datos") };
        std::fs::create_dir_all(app.join("public")).unwrap();
        std::fs::write(app.join("public").join("app.js"), "viejo").unwrap();
        std::fs::write(app.join("public").join("sobra.js"), "se quita").unwrap();
        std::fs::write(app.join(PROGRAMA), "programa viejo").unwrap();
        let a = Actualizador::con(&rutas, app.join(PROGRAMA));
        // Lo pendiente, como lo deja buscar(): un archivo cambia, otro se quita, otro es nuevo y el programa cambia.
        let pend = a.pend();
        std::fs::create_dir_all(pend.join("public")).unwrap();
        std::fs::create_dir_all(pend.join("programa")).unwrap();
        std::fs::write(pend.join("public").join("app.js"), "nuevo").unwrap();
        std::fs::write(pend.join("public").join("otro.js"), "agregado").unwrap();
        std::fs::write(pend.join("programa").join(PROGRAMA), "programa nuevo").unwrap();
        let sha = "a".repeat(40);
        escribir(&pend.join("manifiesto.json"), &json!({ "sha": sha, "anterior": null, "cambia": ["public/app.js", "public/otro.js"],
            "quita": ["public/sobra.js"], "archivos": ["public/app.js", "public/otro.js"], "exe": { "version": "9.9.9" } }));
        assert!(a.hay_pendiente());
        assert_eq!(a.instalar_pendiente(), (4, true));
        let leer_t = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
        assert_eq!(leer_t(&app.join("public").join("app.js")), "nuevo");
        assert_eq!(leer_t(&app.join(PROGRAMA)), "programa nuevo");
        assert_eq!(leer_t(&junto(&app.join(PROGRAMA), ".anterior")), "programa viejo");
        assert!(!app.join("public").join("sobra.js").exists());
        assert!(a.papelera().join("aaaaaaa").join("public").join("sobra.js").exists());
        assert!(a.estado().contains_key("probando"));
        // Primer arranque del nuevo: cuenta el intento. Si vuelve a arrancar sin confirmar, se regresa todo.
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        assert_eq!(a.estado()["probando"]["intentos"], 1);
        assert!(a.revertir());
        assert_eq!(leer_t(&app.join("public").join("app.js")), "viejo");
        assert_eq!(leer_t(&app.join("public").join("sobra.js")), "se quita");
        assert!(!app.join("public").join("otro.js").exists());
        assert_eq!(leer_t(&app.join(PROGRAMA)), "programa viejo");
        assert_eq!(leer_t(&junto(&app.join(PROGRAMA), ".fallida")), "programa nuevo");
        let st = a.estado();
        assert_eq!(st["fallida"], json!(sha));
        assert!(!st.contains_key("probando"));
        // Al arrancar sin prueba en curso, el programa fallido va a la papelera (no se borra).
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        assert!(!junto(&app.join(PROGRAMA), ".fallida").exists());
        assert!(std::fs::read_dir(a.papelera()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("programa-")));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tras_mudarse_desde_electron_sus_archivos_van_a_la_papelera() {
        let tmp = std::env::temp_dir().join(format!("pandora-act3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let rutas = Rutas { app: tmp.clone(), datos: tmp.join("datos") };
        std::fs::create_dir_all(tmp.join("resources").join("app")).unwrap();
        std::fs::create_dir_all(tmp.join("locales")).unwrap();
        std::fs::create_dir_all(tmp.join("public")).unwrap();
        for f in ["resources/app/main.js", "locales/es.pak", "ffmpeg.dll", "LEEME.txt", "Pandora.exe", "Pandora.exe.anterior", "public/app.js"] {
            std::fs::write(tmp.join(f), "x").unwrap();
        }
        let a = Actualizador::con(&rutas, tmp.join("Pandora.exe"));
        let mut st = Map::new();
        st.insert("sha".into(), json!("d".repeat(40)));
        st.insert("migracion".into(), json!({ "desde": "electron", "version": "1.7.0" }));
        a.guardar(st);
        // Primer arranque ya confirmado (sin «probando»): limpia.
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        for f in ["resources", "locales", "ffmpeg.dll", "Pandora.exe.anterior"] { assert!(!tmp.join(f).exists(), "{f}"); }
        for f in ["LEEME.txt", "Pandora.exe", "public/app.js"] { assert!(tmp.join(f).exists(), "{f}"); }
        let st = a.estado();
        assert!(!st.contains_key("migracion"));
        assert_eq!(st["migrada"]["version"], "1.7.0");
        let elec: Vec<_> = std::fs::read_dir(a.papelera()).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(elec.iter().any(|n| n.starts_with("electron-")), "{elec:?}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn confirmar_quita_la_prueba() {
        let tmp = std::env::temp_dir().join(format!("pandora-act2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let rutas = Rutas { app: tmp.clone(), datos: tmp.join("datos") };
        let a = Actualizador::con(&rutas, tmp.join(PROGRAMA));
        let mut st = Map::new();
        st.insert("probando".into(), json!({ "sha": "b", "intentos": 0 }));
        a.guardar(st);
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        a.confirmar();
        assert!(!a.estado().contains_key("probando"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn abrir_otra_vez_durante_la_prueba_no_es_fallo() {
        let tmp = std::env::temp_dir().join(format!("pandora-act4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let rutas = Rutas { app: tmp.clone(), datos: tmp.join("datos") };
        let a = Actualizador::con(&rutas, tmp.join(PROGRAMA));
        // La primera Pandora a prueba sigue abierta (aquí, un proceso cualquiera que sigue vivo).
        let mut otra = std::process::Command::new("cmd").args(["/c", "ping -n 20 127.0.0.1 >nul"]).spawn().unwrap();
        let ahora = chrono::Utc::now().timestamp();
        let mut st = Map::new();
        st.insert("probando".into(), json!({ "sha": "b", "intentos": 1, "pid": otra.id(), "desde": ahora }));
        a.guardar(st);
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        assert_eq!(a.estado()["probando"]["intentos"], 1, "no se tocó la prueba");
        // Ya cerrada, abrir otra vez sí cuenta como fallo (no hay respaldo aquí, así que solo se quita la prueba).
        let _ = otra.kill(); let _ = otra.wait();
        assert!(matches!(a.al_arrancar(), Arranque::Seguir(0)));
        assert!(!a.estado().contains_key("probando"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
