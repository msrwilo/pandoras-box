// Dónde vive cada cosa y cómo se leen y escriben los datos propios de Pandora (carpeta `datos`).
// Mismo formato que la versión de Electron: una carpeta `datos` sirve para las dos.
use serde_json::{Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Rutas {
    /// Carpeta del programa: ahí están `public/` y `config.json`.
    pub app: PathBuf,
    /// Datos propios: ajustes, favoritos, estadísticas, registro, logos, marcas, perfil del navegador.
    pub datos: PathBuf,
}

impl Rutas {
    /// Instalada: `public` junto al .exe y `datos` junto al .exe.
    /// En desarrollo (`cargo run`): la raíz del repositorio, como `npm start` en Electron.
    /// `PANDORA_DATA` manda sobre todo lo demás.
    pub fn detectar() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let app = if exe_dir.join("public").is_dir() { exe_dir } else { repo };
        let datos = std::env::var_os("PANDORA_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| app.join("datos"));
        Rutas { app, datos }
    }

    pub fn publico(&self) -> PathBuf { self.app.join("public") }
    pub fn ajustes(&self) -> PathBuf { self.datos.join("ajustes.json") }
    pub fn config_usuario(&self) -> PathBuf { self.datos.join("config.json") }
    pub fn registro(&self) -> PathBuf { self.datos.join("registro.txt") }
    pub fn marcas(&self) -> PathBuf { self.datos.join("marcas") }
    pub fn favoritos(&self) -> PathBuf { self.datos.join("favoritos.json") }
    pub fn estadisticas(&self) -> PathBuf { self.datos.join("estadisticas.json") }
    pub fn cache_plataformas(&self) -> PathBuf { self.datos.join("cache-plataformas.json") }
}

pub fn leer_json(p: &Path) -> Option<Value> {
    let texto = fs::read_to_string(p).ok()?;
    serde_json::from_str(texto.trim_start_matches('\u{feff}')).ok()
}

/// Escribe JSON con la sangría que usaba Node (`JSON.stringify(obj, null, n)`).
pub fn escribir_json(p: &Path, v: &Value, sangria: usize) -> std::io::Result<()> {
    if let Some(dir) = p.parent() { fs::create_dir_all(dir)?; }
    let ind = vec![b' '; sangria];
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(&ind);
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).map_err(std::io::Error::other)?;
    fs::write(p, buf)
}

/// Fecha como la de Node con `toLocaleString('es-MX', { hour12: false })`: «17/12/2026, 14:03:05».
pub fn fecha() -> String {
    chrono::Local::now().format("%-d/%-m/%Y, %H:%M:%S").to_string()
}

/// Agrega una línea a `datos/registro.txt`. Si pasa de 512 KB, el viejo queda como `registro-anterior.txt`.
pub fn registrar(rutas: &Rutas, msg: &str) {
    // Un candado y una sola escritura por línea: dos avisos al mismo tiempo no se mezclan.
    static CANDADO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = CANDADO.lock().unwrap_or_else(|e| e.into_inner());
    let archivo = rutas.registro();
    let _ = fs::create_dir_all(&rutas.datos);
    if fs::metadata(&archivo).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = fs::rename(&archivo, rutas.datos.join("registro-anterior.txt"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&archivo) {
        let _ = f.write_all(format!("{}  {}\n", fecha(), msg).as_bytes());
    }
    println!("{msg}");
}

pub fn es_launchbox(dir: &str) -> bool {
    !dir.is_empty() && Path::new(dir).join("Data").join("Platforms.xml").is_file()
}

fn absoluta(p: &str) -> String {
    std::path::absolute(p).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string())
}

/// Lugares donde suele estar LaunchBox, para sugerirlos en la bienvenida. Nunca se elige sola.
pub fn buscar_launchbox() -> Vec<String> {
    let mut intentos: Vec<String> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let h = PathBuf::from(home);
        for sub in ["LaunchBox", "Documents\\LaunchBox", "Desktop\\LaunchBox"] {
            intentos.push(h.join(sub).to_string_lossy().into_owned());
        }
    }
    for d in "CDEFGHIJKLMNOPQRSTUVWXYZ".chars() {
        for sub in ["LaunchBox", "Games\\LaunchBox", "Juegos\\LaunchBox", "Emulacion\\LaunchBox", "Emulación\\LaunchBox"] {
            intentos.push(format!("{d}:\\{sub}"));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for d in intentos {
        if es_launchbox(&d) {
            let a = absoluta(&d);
            if !out.contains(&a) { out.push(a); }
        }
    }
    out
}

/// Configuración: la de la app (`config.json`), luego la de `datos` (manda) y luego `LB_PATH`.
pub fn launchbox_configurado(rutas: &Rutas) -> String {
    let mut cfg = Map::new();
    for f in [rutas.app.join("config.json"), rutas.config_usuario()] {
        if let Some(Value::Object(m)) = leer_json(&f) { cfg.extend(m); }
    }
    let mut lb = cfg.get("launchboxPath").and_then(Value::as_str).unwrap_or("").to_string();
    if let Ok(v) = std::env::var("LB_PATH") { lb = v; }
    if lb.is_empty() { lb } else { absoluta(&lb) }
}

/// Guarda la carpeta de LaunchBox elegida en `datos/config.json` sin perder lo demás.
pub fn guardar_launchbox(rutas: &Rutas, lb: &str) {
    let mut cfg = match leer_json(&rutas.config_usuario()) { Some(Value::Object(m)) => m, _ => Map::new() };
    cfg.insert("launchboxPath".into(), Value::String(lb.to_string()));
    let _ = escribir_json(&rutas.config_usuario(), &Value::Object(cfg), 1);
}
