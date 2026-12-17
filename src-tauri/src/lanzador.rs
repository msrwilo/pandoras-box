// Lanzador: arma la línea de comandos igual que LaunchBox y vigila el juego mientras corre.
// Hace lo que hacía lib/launch.js en la versión de Electron (mismos mensajes en el registro y mismas respuestas).
use crate::biblioteca::AppAdicional;
use crate::meta::Juego;
use crate::servidor::Comun;
use crate::ventanas;
use crate::xml::{self, Registro};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn bloqueo<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn ahora_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

// ---------- Rutas de LaunchBox (como path de Node en Windows) ----------

fn es_absoluta(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || p.starts_with("\\\\")
}

/// Rutas de LaunchBox: relativas a su carpeta o absolutas (H:\...).
fn resolver(lb: &str, p: &str) -> String {
    if p.is_empty() { return String::new(); }
    let ruta = if es_absoluta(p) { Path::new(p).to_path_buf() } else { Path::new(lb).join(p) };
    std::path::absolute(&ruta).unwrap_or(ruta).to_string_lossy().into_owned()
}

fn nombre_base(p: &str) -> &str {
    let p = p.trim_end_matches(['\\', '/']);
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

/// `path.dirname` de Node: «.» cuando no hay carpeta.
fn carpeta(p: &str) -> String {
    match Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()) { Some(d) if !d.is_empty() => d, _ => ".".into() }
}

/// `path.extname` de Node.
fn extension(p: &str) -> String {
    let b = nombre_base(p);
    match b.rfind('.') { Some(i) if i > 0 => b[i..].to_lowercase(), _ => String::new() }
}

/// `.replace(/\.[^.]+$/, '')`: quita la última extensión.
fn sin_extension(n: &str) -> &str {
    match n.rfind('.') { Some(i) if i + 1 < n.len() => &n[..i], _ => n }
}

/// Reemplazo sin distinguir mayúsculas (las marcas %romfile% y compañía son ASCII).
fn reemplazar_sin_mayusculas(texto: &str, marca: &str, por: &str) -> String {
    let min = texto.to_ascii_lowercase();
    let mut out = String::with_capacity(texto.len());
    let mut desde = 0;
    while let Some(i) = min[desde..].find(marca) {
        out.push_str(&texto[desde..desde + i]);
        out.push_str(por);
        desde += i + marca.len();
    }
    out.push_str(&texto[desde..]);
    out
}

// ---------- Configuración que sale de LaunchBox ----------

/// El atajo de LaunchBox para salir del juego (InputBindings.xml): «mantener» un botón y «presionar» otro.
#[derive(Clone, Debug, PartialEq)]
pub struct AtajoSalida { pub lista: Vec<String>, pub mantener: Option<String>, pub presionar: String }

impl AtajoSalida {
    pub fn a_json(&self) -> Value { json!({ "list": self.lista, "hold": self.mantener, "press": self.presionar }) }
}

/// Sus números de botón siguen el orden de XInput: 1 A, 2 B, 3 X, 4 Y, 5 LB, 6 RB, 7 Vista, 8 Menú, 9 LS, 10 RS.
fn boton_de_launchbox(n: &str) -> Option<&'static str> {
    Some(match n {
        "Button1" => "a", "Button2" => "b", "Button3" => "x", "Button4" => "y", "Button5" => "lb", "Button6" => "rb",
        "Button7" => "view", "Button8" => "menu", "Button9" => "ls", "Button10" => "rs",
        "TriggerLeft" => "lt", "TriggerRight" => "rt", "DPadUp" => "up", "DPadDown" => "down", "DPadLeft" => "left", "DPadRight" => "right",
        _ => return None,
    })
}

pub fn leer_atajo(registros: &[Registro]) -> Option<AtajoSalida> {
    let accion = |a: &str| registros.iter().find(|x| x.get("InputAction").map(String::as_str) == Some(a));
    let b = accion("BigBoxExitGame").or_else(|| accion("LaunchBoxExitGame"))?;
    let mantener = b.get("ControllerHoldBinding").and_then(|s| boton_de_launchbox(s)).map(String::from);
    let presionar = b.get("ControllerBinding").and_then(|s| boton_de_launchbox(s))?.to_string();
    let lista = match &mantener { Some(m) => vec![m.clone(), presionar.clone()], None => vec![presionar.clone()] };
    Some(AtajoSalida { lista, mantener, presionar })
}

#[derive(Default)]
struct Conf {
    lb: String,
    emuladores: HashMap<String, Registro>,
    lineas_por_plataforma: HashMap<String, Registro>,
    atajo: Option<AtajoSalida>,
}

/// Lo que se va a ejecutar.
#[derive(Debug, PartialEq)]
pub struct Comando {
    pub exe: String,
    pub args: String,
    pub cwd: String,
    pub tipo: &'static str,
    pub via: String,
    pub rom: Option<String>,
    pub revisar: Option<String>,
}

impl Comando {
    /// Con las mismas claves que `build()` de launch.js, para compararlos.
    fn a_json(&self) -> Value {
        let mut o = Map::new();
        for (k, v) in [("exe", &self.exe), ("args", &self.args), ("cwd", &self.cwd)] { o.insert(k.into(), json!(v)); }
        o.insert("kind".into(), json!(self.tipo));
        o.insert("via".into(), json!(self.via));
        if let Some(r) = &self.rom { o.insert("rom".into(), json!(r)); o.insert("needsRom".into(), json!(true)); }
        if let Some(r) = &self.revisar { o.insert("check".into(), json!(r)); }
        Value::Object(o)
    }
}

impl Conf {
    fn cargar(lb: &str) -> Conf {
        let datos = Path::new(lb).join("Data");
        let atajo = leer_atajo(&xml::registros(&xml::leer(&datos.join("InputBindings.xml")), "InputBinding"));
        let texto = xml::leer(&datos.join("Emulators.xml"));
        let emuladores = xml::registros(&texto, "Emulator").into_iter()
            .map(|e| (e.get("ID").cloned().unwrap_or_else(|| "undefined".into()), e)).collect();
        // Una misma plataforma puede tener varias líneas para el mismo emulador (un núcleo por línea):
        // como LaunchBox, se usa la marcada como predeterminada; si ninguna lo está, la primera.
        let mut lineas: HashMap<String, Registro> = HashMap::new();
        for m in xml::registros(&texto, "EmulatorPlatform") {
            let k = format!("{}|{}", m.get("Emulator").map(String::as_str).unwrap_or("undefined"), m.get("Platform").map(String::as_str).unwrap_or("undefined"));
            let es_pred = |r: &Registro| r.get("Default").map(String::as_str) == Some("true");
            let reemplaza = match lineas.get(&k) { None => true, Some(prev) => es_pred(&m) && !es_pred(prev) };
            if reemplaza { lineas.insert(k, m); }
        }
        Conf { lb: lb.to_string(), emuladores, lineas_por_plataforma: lineas, atajo }
    }

    /// `build`: la línea de comandos de un juego o de una de sus aplicaciones adicionales.
    fn armar(&self, juego: &Juego, app: Option<&AppAdicional>) -> Result<Comando, String> {
        let (ruta, linea) = match app { Some(a) => (&a.ruta_app, &a.linea), None => (&juego.ruta_app, &juego.linea) };
        let objetivo = resolver(&self.lb, ruta);
        let usa_emu = match app { Some(a) => a.usa_emulador, None => !juego.emulador.is_empty() };
        let emu_id = match app { Some(a) if !a.emulador_id.is_empty() => &a.emulador_id, _ => &juego.emulador };
        let emu = if usa_emu && !emu_id.is_empty() { self.emuladores.get(emu_id) } else { None };
        if usa_emu && !emu_id.is_empty() && emu.is_none() { return Err("El emulador asignado a este juego ya no existe en LaunchBox.".into()); }

        if let Some(emu) = emu {
            let campo = |k: &str| emu.get(k).map(String::as_str).unwrap_or("");
            let exe = resolver(&self.lb, campo("ApplicationPath"));
            let mut cmd = linea.trim().to_string();
            if cmd.is_empty() {
                let k = format!("{}|{}", emu.get("ID").map(String::as_str).unwrap_or("undefined"), juego.plataforma.as_deref().unwrap_or("undefined"));
                cmd = match self.lineas_por_plataforma.get(&k).and_then(|pc| pc.get("CommandLine")) {
                    Some(c) => c.trim().to_string(),
                    None => campo("CommandLine").trim().to_string(),
                };
            }
            let mut rom = objetivo.clone();
            if campo("FileNameWithoutExtensionAndPath") == "true" { rom = sin_extension(nombre_base(&rom.replace('\\', "/"))).to_string(); }
            let citado = if campo("NoQuotes") == "true" { rom.clone() } else { format!("\"{rom}\"") };
            let min = cmd.to_ascii_lowercase();
            let args = if min.contains("%romfile%") || min.contains("%romlocation%") || min.contains("%romname%") {
                let a = reemplazar_sin_mayusculas(&cmd, "%romfile%", &rom);
                let a = reemplazar_sin_mayusculas(&a, "%romlocation%", &carpeta(&objetivo));
                reemplazar_sin_mayusculas(&a, "%romname%", sin_extension(nombre_base(&objetivo)))
            } else if cmd.is_empty() {
                citado
            } else {
                format!("{cmd}{}{citado}", if campo("NoSpace") == "true" { "" } else { " " })
            };
            return Ok(Comando { cwd: carpeta(&exe), exe, args, tipo: "emulador", via: campo("Title").to_string(), rom: Some(objetivo), revisar: None });
        }

        let ext = extension(&objetivo);
        let raiz = resolver(&self.lb, &juego.carpeta_raiz);
        let cwd = if raiz.is_empty() { carpeta(&objetivo) } else { raiz };
        let via = nombre_base(&objetivo).to_string();
        if ext == ".exe" {
            return Ok(Comando { exe: objetivo, args: linea.clone(), cwd, tipo: "programa", via, rom: None, revisar: None });
        }
        if ext == ".bat" || ext == ".cmd" {
            return Ok(Comando { exe: "cmd.exe".into(), args: format!("/c \"\"{objetivo}\" {linea}\""), cwd, tipo: "programa", via, rom: None, revisar: Some(objetivo) });
        }
        // Accesos directos (.lnk), enlaces (.url, steam://) y cualquier otro archivo: los abre Windows.
        Ok(Comando { exe: "cmd.exe".into(), args: format!("/c start \"\" /wait \"{objetivo}\""), cwd, tipo: "acceso", via: "Windows".into(), rom: None, revisar: Some(objetivo) })
    }
}

// ---------- Partida en curso ----------

struct Partida {
    n: u64,
    pid: u32,
    raiz: u32,
    id: String,
    titulo: String,
    desde: i64,
    inicio: Instant,
    tipo: &'static str,
    via: String,
    seguido: bool,
    frente: Option<isize>,
    veces_al_frente: u32,
    estuvo_al_frente: bool,
    altas: HashSet<u32>,
    oculta: bool,
    huerfanos: HashMap<u32, String>,
    codigo: Option<i64>,
    cerrando: bool,
    /// El proceso que se abrió ya terminó, pero se sigue con un hijo que dejó vivo (emuladores que se relanzan).
    sigue_con_hijo: bool,
}

#[derive(Default)]
pub struct Lanzador {
    conf: Mutex<Conf>,
    partida: Mutex<Option<Partida>>,
    ultima: Mutex<Option<Value>>,
    cuenta: AtomicU64,
}

impl Lanzador {
    /// `load`: lee Emulators.xml y el atajo para salir. Se llama cada vez que se lee la biblioteca.
    pub fn cargar(&self, e: &crate::servidor::Estado, lb: &str) {
        let c = Conf::cargar(lb);
        if let Some(a) = &c.atajo {
            e.log(&format!("Atajo de LaunchBox para salir: mantener {} y presionar {}", a.mantener.as_deref().unwrap_or("—"), a.presionar));
        }
        *bloqueo(&self.conf) = c;
    }

    pub fn atajo(&self) -> Option<AtajoSalida> { bloqueo(&self.conf).atajo.clone() }

    /// `/api/status`.
    pub fn estado(&self) -> Value {
        let corriendo = bloqueo(&self.partida).as_ref().map(|p| json!({
            "id": p.id, "title": p.titulo, "since": p.desde, "kind": p.tipo, "via": p.via, "tracked": p.seguido,
        })).unwrap_or(Value::Null);
        json!({
            "running": corriendo,
            "last": bloqueo(&self.ultima).clone().unwrap_or(Value::Null),
            "exitBinding": self.atajo().map(|a| a.a_json()).unwrap_or(Value::Null),
        })
    }
}

/// Aviso a la ventana (minimizarse o volver) más una línea en el registro.
fn ocultar_pandora(e: &Comun, p: &mut Partida, por: &str) {
    if p.oculta { return; }
    p.oculta = true;
    e.log(&format!("Pandora se minimiza: {por}"));
    e.avisar("game-window");
}

/// `launch`.
pub fn lanzar(e: &Comun, id: &str, app_id: Option<&str>) -> Value {
    let lib = e.biblioteca();
    let Some(juego) = lib.juego(id) else { return json!({ "error": "No encuentro ese juego." }) };
    let app = app_id.and_then(|a| lib.apps.get(a));
    let l = &e.lanzador;
    let mut g = bloqueo(&l.partida);
    if let Some(p) = g.as_ref() { return json!({ "error": format!("Ya está abierto «{}».", p.titulo) }); }
    let c = match bloqueo(&l.conf).armar(juego, app) { Ok(c) => c, Err(err) => return json!({ "error": err }) };
    // Solo para pruebas (pruebas/lineas.js): PANDORA_EN_SECO=1 devuelve la línea armada sin abrir nada.
    if std::env::var_os("PANDORA_EN_SECO").is_some() { return json!({ "dry": c.a_json() }); }
    let debe_existir = if c.tipo == "emulador" { &c.exe } else { c.revisar.as_ref().unwrap_or(&c.exe) };
    if !Path::new(debe_existir).exists() {
        return json!({ "error": format!("No encuentro {}: {debe_existir}", if c.tipo == "emulador" { "el emulador" } else { "el archivo" }) });
    }
    if let Some(rom) = &c.rom {
        if !Path::new(rom).exists() { return json!({ "error": format!("No encuentro el juego: {rom}") }); }
    }

    let mut cmd = std::process::Command::new(&c.exe);
    cmd.current_dir(&c.cwd).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // La línea va tal cual (como `windowsVerbatimArguments` en Node): LaunchBox ya la trae con sus comillas.
        if !c.args.is_empty() { cmd.raw_arg(&c.args); }
    }
    let titulo = match app { Some(a) if !a.nombre.is_empty() => format!("{} {}", juego.titulo, a.nombre), _ => juego.titulo.clone() };
    let n = l.cuenta.fetch_add(1, Ordering::Relaxed) + 1;
    let linea = format!("\"{}\" {}", c.exe, c.args);
    let hijo = cmd.spawn();
    let pid = hijo.as_ref().map(|h| h.id()).unwrap_or(0);
    *g = Some(Partida {
        n, pid, raiz: pid, id: juego.id.clone(), titulo: titulo.clone(), desde: ahora_ms(), inicio: Instant::now(), tipo: c.tipo, via: c.via.clone(),
        seguido: true, frente: None, veces_al_frente: 0, estuvo_al_frente: false, altas: HashSet::new(), oculta: false,
        huerfanos: HashMap::new(), codigo: None, cerrando: false, sigue_con_hijo: false,
    });
    e.log(&format!("Abrir «{titulo}» (pid {pid}): {linea}"));
    match hijo {
        Err(err) => {
            e.avisar("game-start");
            e.log(&format!("Error al abrir: {err}"));
            terminar(e, &mut g, Some(format!("No se pudo abrir: {err}")));
        }
        Ok(mut hijo) => {
            ventanas::permitir_frente(pid);
            let e2 = e.clone();
            std::thread::spawn(move || {
                let codigo = hijo.wait().ok().and_then(|s| s.code()).map(|c| c as u32 as i64);
                al_terminar_el_proceso(&e2, n, pid, codigo);
            });
            drop(g);
            vigilar(e, n);
            e.avisar("game-start");
        }
    }
    println!("Jugando: {} -> {linea}", juego.titulo);
    json!({ "ok": true, "command": linea, "via": c.via })
}

fn al_terminar_el_proceso(e: &Comun, n: u64, pid: u32, codigo: Option<i64>) {
    e.log(&format!("El proceso {pid} terminó (código {})", codigo.map(|c| c.to_string()).unwrap_or_else(|| "null".into())));
    let mut g = bloqueo(&e.lanzador.partida);
    let Some(p) = g.as_mut().filter(|p| p.n == n) else { return };
    // Si un acceso directo regresa enseguida (Steam, URL), no podemos seguir el juego.
    if p.tipo == "acceso" && p.inicio.elapsed() < Duration::from_secs(8) {
        p.seguido = false;
        ocultar_pandora(e, p, "acceso directo");
        return;
    }
    // Algunos emuladores se relanzan a sí mismos: si queda un hijo vivo con ventana, seguimos con él.
    if !p.huerfanos.is_empty() {
        let vivos = ventanas::ventanas_de(&p.huerfanos.keys().copied().collect());
        if let Some(v) = vivos.first() {
            p.raiz = v.pid;
            p.sigue_con_hijo = true;
            e.log(&format!("Sigo con el proceso hijo {}", v.pid));
            return;
        }
    }
    p.codigo = codigo;
    terminar(e, &mut g, None);
}

/// `finish`.
fn terminar(e: &Comun, g: &mut MutexGuard<'_, Option<Partida>>, error: Option<String>) {
    let Some(r) = g.take() else { return };
    let segundos = (r.inicio.elapsed().as_millis() as f64 / 1000.0).round() as i64;
    // El emulador terminó con error y no lo cerraste tú: si fue enseguida, el juego no abrió bien y se avisa;
    // si fue después de jugar, solo se anota (algunos núcleos fallan al cerrar aunque el juego sí corrió).
    let mut error = error;
    let mal = error.is_none() && !r.cerrando && r.codigo.is_some_and(|c| c != 0);
    if mal {
        let c = r.codigo.unwrap_or(0);
        let texto = if c > 0xffff { format!("0x{:X}", c as u32) } else { c.to_string() };
        if segundos < 10 { error = Some(format!("No abrió bien (el emulador terminó con error {texto}). Revisa el emulador de esta plataforma en LaunchBox.")); }
        else { e.log(&format!("«{}» terminó con error {texto} después de {segundos} s (el juego sí corrió)", r.titulo)); }
    }
    *bloqueo(&e.lanzador.ultima) = Some(json!({ "id": r.id, "title": r.titulo, "seconds": segundos, "error": error, "at": ahora_ms() }));
    e.log(&format!("Fin de «{}» tras {segundos} s{}", r.titulo, error.as_ref().map(|x| format!(" · {x}")).unwrap_or_default()));
    if error.is_none() && segundos > 5 { anotar_partida(e, &r.id, segundos); }
    e.avisar("game-end");
}

fn como_numero(v: Option<&Value>) -> f64 { v.and_then(Value::as_f64).unwrap_or(0.0) }
fn numero(x: f64) -> Value { if x.fract() == 0.0 && x.abs() < 9e15 { json!(x as i64) } else { json!(x) } }

/// `onEnd`: suma la partida a datos/estadisticas.json.
fn anotar_partida(e: &Comun, id: &str, segundos: i64) {
    {
        let mut st = bloqueo(&e.stats);
        let s = st.entry(id.to_string()).or_insert_with(|| json!({ "plays": 0, "seconds": 0, "last": "" }));
        if let Value::Object(m) = s {
            let veces = como_numero(m.get("plays")) + 1.0;
            let tiempo = como_numero(m.get("seconds")) + segundos as f64;
            m.insert("plays".into(), numero(veces));
            m.insert("seconds".into(), numero(tiempo));
            let ahora = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
            m.insert("last".into(), json!(&ahora[..10]));
            // lastAt ordena bien las partidas de un mismo día (Recientes)
            m.insert("lastAt".into(), json!(ahora));
        }
        let _ = crate::datos::escribir_json(&e.rutas.estadisticas(), &Value::Object(st.clone()), 1);
    }
    e.recs_ver.fetch_add(1, Ordering::Relaxed);
}

/// `close`.
pub fn cerrar(e: &Comun, por: &str) -> Value {
    let mut g = bloqueo(&e.lanzador.partida);
    let Some(p) = g.as_mut() else { return json!({ "ok": true }) };
    e.log(&format!("Cerrar juego: {por}"));
    p.cerrando = true;
    if !p.seguido { terminar(e, &mut g, None); return json!({ "ok": true }); }
    let n = p.n;
    let mut pids: Vec<u32> = vec![p.pid, p.raiz];
    pids.extend(p.huerfanos.keys().copied());
    pids.sort_unstable();
    pids.dedup();
    drop(g);
    // Primero se le pide cerrar (guarda partida), luego a la fuerza si no responde.
    for &pid in &pids { taskkill(pid, false); }
    let e2 = e.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        if bloqueo(&e2.lanzador.partida).as_ref().is_some_and(|p| p.n == n) { for &pid in &pids { taskkill(pid, true); } }
        std::thread::sleep(Duration::from_secs(4));
        let mut g = bloqueo(&e2.lanzador.partida);
        if g.as_ref().is_some_and(|p| p.n == n) { terminar(&e2, &mut g, None); }
    });
    json!({ "ok": true })
}

fn taskkill(pid: u32, fuerza: bool) {
    let mut c = std::process::Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T"]);
    if fuerza { c.arg("/F"); }
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Ok(mut h) = c.spawn() { std::thread::spawn(move || { let _ = h.wait(); }); }
}

// ---------- Vigía: combinación para salir, ventana al frente y prioridad ----------

fn mascara(b: &str) -> u16 {
    match b {
        "up" => 0x1, "down" => 0x2, "left" => 0x4, "right" => 0x8, "menu" => 0x10, "view" => 0x20, "ls" => 0x40, "rs" => 0x80,
        "lb" => 0x100, "rb" => 0x200, "a" => 0x1000, "b" => 0x2000, "x" => 0x4000, "y" => 0x8000, _ => 0,
    }
}

#[derive(Debug, PartialEq)]
pub struct Combinacion { pub lista: Vec<String>, pub mascara: u16, pub lt: bool, pub rt: bool, pub sostener_ms: f64, pub de: &'static str }

fn texto_de(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => "null".into(), otro => otro.to_string() } }

/// Por defecto se usa el mismo atajo que LaunchBox y se dispara al instante, como en LaunchBox.
/// Si eliges otra combinación en Pandora, se usa la tuya (sostenida el tiempo que elijas, o al instante).
pub fn combinacion(ajustes: &Map<String, Value>, atajo: Option<&AtajoSalida>) -> Combinacion {
    let usa_lb = ajustes.get("exitFromLaunchBox") != Some(&Value::Bool(false)) && atajo.is_some();
    let lista: Vec<String> = match (usa_lb, atajo) {
        (true, Some(a)) => a.lista.clone(),
        _ => match ajustes.get("exitCombo") {
            Some(Value::Array(c)) if c.len() >= 2 => c.iter().map(texto_de).collect(),
            _ => vec!["ls".into(), "rs".into(), "b".into()],
        },
    };
    let sostener = match ajustes.get("exitHold") {
        None | Some(Value::Null) => 0.0,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => { let t = s.trim(); if t.is_empty() { 0.0 } else { t.parse().unwrap_or(0.0) } }
        Some(Value::Bool(b)) => if *b { 1.0 } else { 0.0 },
        _ => 0.0,
    };
    let sostener_ms = if usa_lb { 0.0 } else { (sostener * 1000.0).clamp(0.0, 3000.0) };
    let (mut m, mut lt, mut rt) = (0u16, false, false);
    for b in &lista { match b.as_str() { "lt" => lt = true, "rt" => rt = true, otro => m |= mascara(otro) } }
    Combinacion { lista, mascara: m, lt, rt, sostener_ms, de: if usa_lb { "LaunchBox" } else { "Pandora" } }
}

fn ajustes(e: &Comun) -> Map<String, Value> {
    match crate::datos::leer_json(&e.rutas.ajustes()) { Some(Value::Object(m)) => m, _ => Map::new() }
}

/// `startWatch`: un hilo que revisa 20 veces por segundo mientras dure la partida `n`.
fn vigilar(e: &Comun, n: u64) {
    let combo = combinacion(&ajustes(e), e.lanzador.atajo().as_ref());
    e.log(&format!(
        "Combinación para salir ({}): {} ({})",
        combo.de, combo.lista.join(" + "),
        if combo.sostener_ms > 0.0 { format!("{} ms", combo.sostener_ms) } else { "al instante".into() }
    ));
    let hay_xinput = !ventanas::nombre_xinput().is_empty();
    if !hay_xinput { e.log("Sin XInput: la combinación para salir no funciona en esta partida"); }
    let e = e.clone();
    std::thread::spawn(move || {
        let (mut sostenido, mut tick, mut suelto, mut ultimo): (f64, u64, f64, Option<Instant>) = (0.0, 0, 0.0, None);
        let mut detalle = false;
        let (mut ultimo_boton, mut avisos_botones) = (0u16, 0u32);
        loop {
            std::thread::sleep(Duration::from_millis(50));
            tick += 1;
            if tick == 1 || tick % 20 == 0 { detalle = matches!(ajustes(&e).get("logDetail"), Some(v) if !matches!(v, Value::Null | Value::Bool(false)) && v != &json!(0) && v != &json!("")); }
            // 1) Controles: 20 veces por segundo.
            let mut cerrar_ahora = false;
            if hay_xinput {
                let ps = ventanas::controles();
                if detalle && (tick == 1 || tick % 200 == 0) {
                    let botones: Vec<String> = ps.iter().map(|p| format!("0x{:x}", p.botones)).collect();
                    e.log(&format!("Controles vistos: {}{}", ps.len(), if ps.is_empty() { String::new() } else { format!(" · botones {}", botones.join(", ")) }));
                }
                let todos = ps.iter().fold(0u16, |m, p| m | p.botones);
                if detalle && todos != 0 && todos != ultimo_boton { avisos_botones += 1; if avisos_botones <= 15 { e.log(&format!("Botones presionados: 0x{todos:x} (se busca 0x{:x})", combo.mascara)); } }
                ultimo_boton = todos;
                let puesta = ps.iter().any(|p| (p.botones & combo.mascara) == combo.mascara && (!combo.lt || p.lt > 100) && (!combo.rt || p.rt > 100));
                // Tolera parpadeos cortos (apretar un stick mientras se presiona otro botón no siempre es parejo).
                let ahora = Instant::now();
                let paso = ultimo.map(|u| (ahora - u).as_millis().min(250) as f64).filter(|p| *p > 0.0).unwrap_or(50.0);
                ultimo = Some(ahora);
                if puesta {
                    if sostenido == 0.0 && combo.sostener_ms > 0.0 { e.log("Combinación detectada, sosteniendo…"); }
                    sostenido += paso;
                    suelto = 0.0;
                    if sostenido >= combo.sostener_ms { sostenido = -1e9; cerrar_ahora = true; }
                } else if sostenido > 0.0 {
                    suelto += paso;
                    if suelto > 300.0 { sostenido = 0.0; suelto = 0.0; }
                }
            }
            if cerrar_ahora {
                if !bloqueo(&e.lanzador.partida).as_ref().is_some_and(|p| p.n == n) { return; }
                cerrar(&e, &format!("combinación {}", combo.lista.join("+")));
            }
            // 2) Ventana del juego y prioridad: cada 0.5 s al principio, luego cada 3 s.
            let mut g = bloqueo(&e.lanzador.partida);
            let Some(p) = g.as_mut().filter(|p| p.n == n) else { return };
            let edad = p.inicio.elapsed().as_millis() as u64;
            if p.seguido && tick % (if edad < 30_000 { 10 } else { 60 }) == 0 {
                if ver_ventanas(&e, p, edad) { terminar(&e, &mut g, None); return; }
            }
            if let Some(p) = g.as_mut() {
                if !p.oculta && edad > 15_000 { ocultar_pandora(&e, p, "el juego no mostró ventana en 15 s"); }
            }
        }
    });
}

/// `manage`. Devuelve `true` si el juego ya no está (solo pasa cuando se seguía a un hijo que quedó vivo).
fn ver_ventanas(e: &Comun, r: &mut Partida, edad: u64) -> bool {
    // Electron no notaba cuándo terminaba ese hijo y la partida quedaba abierta hasta cerrarla a mano.
    if r.sigue_con_hijo && !ventanas::vivo(r.raiz) {
        e.log(&format!("El proceso hijo {} terminó", r.raiz));
        return true;
    }
    let mut ids = ventanas::arbol(r.raiz);
    for pid in r.huerfanos.keys() { ids.entry(*pid).or_default(); }
    r.huerfanos = ids.clone();
    for (pid, exe) in &ids {
        let min = exe.to_ascii_lowercase();
        if !r.altas.contains(pid) && !matches!(min.as_str(), "cmd.exe" | "conhost.exe" | "powershell.exe") {
            if ventanas::prioridad_alta(*pid) { e.log(&format!("Prioridad alta: {} ({pid})", if exe.is_empty() { pid.to_string() } else { exe.clone() })); }
            r.altas.insert(*pid);
        }
    }
    let ventanas_juego = ventanas::ventanas_de(&ids.keys().copied().collect());
    let Some(v) = ventanas_juego.first() else { return false };
    let (_, pid_frente) = ventanas::al_frente_ahora();
    let mia = ids.contains_key(&pid_frente);
    if r.frente != Some(v.hwnd) {
        r.frente = Some(v.hwnd);
        let exe = ids.get(&v.pid).filter(|x| !x.is_empty()).cloned().unwrap_or_else(|| v.pid.to_string());
        e.log(&format!("Ventana del juego: «{}» ({exe})", v.titulo));
    }
    if mia { r.estuvo_al_frente = true; }
    // Solo se insiste mientras el juego no haya estado nunca al frente; después se respeta lo que hagas.
    if !mia && !r.estuvo_al_frente && edad < 25_000 && r.veces_al_frente < 6 {
        r.veces_al_frente += 1;
        let hwnd = v.hwnd;
        let mut como = e.en_hilo_de_ventana(move || ventanas::poner_al_frente(hwnd)).unwrap_or("sin respuesta");
        if como != "directo" && como != "forzado" { como = ventanas::rescatar(hwnd).unwrap_or(como); }
        e.log(&format!("Al frente ({como})"));
        // Aunque Windows se resista, al minimizarse Pandora el juego queda como la siguiente ventana.
        ocultar_pandora(e, r, "juego puesto al frente");
        return false;
    }
    if mia || ventanas::al_frente_ahora().1 == v.pid { ocultar_pandora(e, r, "el juego ya está al frente"); }
    false
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn reg(pares: &[(&str, &str)]) -> Registro { pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }

    fn juego(ruta: &str, emu: &str, linea: &str, plat: &str) -> Juego {
        let mut j = Juego::normalizar(&reg(&[("ID", "j1"), ("Title", "Juego"), ("Platform", plat)])).unwrap();
        j.ruta_app = ruta.into(); j.emulador = emu.into(); j.linea = linea.into();
        j
    }

    fn conf() -> Conf {
        let mut c = Conf { lb: "E:\\LaunchBox".into(), ..Default::default() };
        c.emuladores.insert("e1".into(), reg(&[("ID", "e1"), ("Title", "RetroArch"), ("ApplicationPath", "Emulators\\RetroArch\\retroarch.exe"), ("CommandLine", "-f")]));
        c.emuladores.insert("e2".into(), reg(&[("ID", "e2"), ("Title", "MAME"), ("ApplicationPath", "D:\\mame\\mame.exe"), ("CommandLine", "%romname% -skip_gameinfo"), ("NoQuotes", "true")]));
        c.lineas_por_plataforma.insert("e1|Nintendo 64".into(), reg(&[("Emulator", "e1"), ("Platform", "Nintendo 64"), ("CommandLine", "-L cores\\n64.dll -f")]));
        c
    }

    #[test]
    fn linea_de_emulador_con_nucleo_de_la_plataforma() {
        let c = conf().armar(&juego("Games\\N64\\Mario.z64", "e1", "", "Nintendo 64"), None).unwrap();
        assert_eq!(c.exe, "E:\\LaunchBox\\Emulators\\RetroArch\\retroarch.exe");
        assert_eq!(c.args, "-L cores\\n64.dll -f \"E:\\LaunchBox\\Games\\N64\\Mario.z64\"");
        assert_eq!(c.cwd, "E:\\LaunchBox\\Emulators\\RetroArch");
        assert_eq!((c.tipo, c.via.as_str()), ("emulador", "RetroArch"));
        // Sin línea para la plataforma: la del emulador.
        let c = conf().armar(&juego("H:/roms/x.sfc", "e1", "", "SNES"), None).unwrap();
        assert_eq!(c.args, "-f \"H:\\roms\\x.sfc\"");
    }

    #[test]
    fn marcas_romname_y_sin_comillas() {
        let c = conf().armar(&juego("Games\\MAME\\sf2.zip", "e2", "", "Arcade"), None).unwrap();
        assert_eq!(c.args, "sf2 -skip_gameinfo");
        assert_eq!(c.cwd, "D:\\mame");
    }

    #[test]
    fn programas_bat_y_accesos() {
        let mut j = juego("Games\\PC\\juego.exe", "", "-windowed", "Windows");
        let c = conf().armar(&j, None).unwrap();
        assert_eq!((c.exe.as_str(), c.args.as_str(), c.cwd.as_str()), ("E:\\LaunchBox\\Games\\PC\\juego.exe", "-windowed", "E:\\LaunchBox\\Games\\PC"));
        j.ruta_app = "C:\\Juegos\\a.BAT".into();
        let c = conf().armar(&j, None).unwrap();
        assert_eq!(c.args, "/c \"\"C:\\Juegos\\a.BAT\" -windowed\"");
        j.ruta_app = "C:\\Juegos\\Steam.url".into();
        let c = conf().armar(&j, None).unwrap();
        assert_eq!((c.tipo, c.args.as_str(), c.via.as_str()), ("acceso", "/c start \"\" /wait \"C:\\Juegos\\Steam.url\"", "Windows"));
        assert!(conf().armar(&juego("x.iso", "nada", "", "PS2"), None).is_err());
    }

    #[test]
    fn atajo_y_combinacion() {
        let a = leer_atajo(&[reg(&[("InputAction", "BigBoxExitGame"), ("ControllerHoldBinding", "Button7"), ("ControllerBinding", "Button8")])]).unwrap();
        assert_eq!(a.lista, vec!["view", "menu"]);
        let c = combinacion(&Map::new(), Some(&a));
        assert_eq!((c.mascara, c.sostener_ms, c.de), (0x30, 0.0, "LaunchBox"));
        let mut aj = Map::new();
        aj.insert("exitFromLaunchBox".into(), json!(false));
        aj.insert("exitHold".into(), json!(1.5));
        let c = combinacion(&aj, Some(&a));
        assert_eq!((c.lista.join("+"), c.mascara, c.sostener_ms), ("ls+rs+b".into(), 0x20C0, 1500.0));
    }
}
