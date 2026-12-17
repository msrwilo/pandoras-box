// Medios de LaunchBox (imágenes, videos, música, manuales): los busca en las carpetas de LaunchBox y los
// empareja con cada juego por su título, igual que server.js («Índice de medios»). Solo lectura.
// LaunchBox nombra los archivos «Título-01.ext» y cambia : ' / etc. por «_».
use crate::meta::Juego;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

const REGIONES: [&str; 13] = ["", "north america", "united states", "usa", "world", "canada", "europe", "united kingdom", "australia", "latin america", "mexico", "spain", "japan"];

const EXT_IMG: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const EXT_VID: [&str; 7] = ["mp4", "webm", "m4v", "mkv", "avi", "mov", "flv"];
pub const EXT_AUD: [&str; 7] = ["mp3", "ogg", "wav", "flac", "m4a", "aac", "opus"];
const EXT_DOC: [&str; 6] = ["pdf", "cbz", "cbr", "html", "htm", "txt"];

const GRUPOS_IMAGEN: [(&str, &[&str]); 10] = [
    ("box", &["Box - Front", "Box - Front - Reconstructed", "Fanart - Box - Front"]),
    ("box3d", &["Box - 3D"]),
    ("cart", &["Disc", "Cart - Front", "Cart - 3D", "Fanart - Disc", "Fanart - Cart - Front"]),
    ("logo", &["Clear Logo"]),
    ("back", &["Box - Back", "Box - Back - Reconstructed"]),
    ("shots", &["Screenshot - Gameplay", "Screenshot - Game Title", "Screenshot - Game Select", "Screenshot - High Scores", "Screenshot - Game Over"]),
    ("fanart", &["Fanart - Background"]),
    ("marquee", &["Arcade - Marquee", "Banner"]),
    ("flyer", &["Advertisement Flyer - Front", "Advertisement Flyer - Back"]),
    ("cabinet", &["Arcade - Cabinet", "Arcade - Control Panel", "Arcade - Circuit Board"]),
];

/// `/\.(ext|ext)$/i` sobre una ruta o nombre.
pub fn tiene_ext(archivo: &str, exts: &[&str]) -> bool {
    let Some((_, e)) = archivo.rsplit_once('.') else { return false };
    let e = e.to_lowercase();
    !e.is_empty() && exts.contains(&e.as_str())
}
fn es_img(r: &str) -> bool { tiene_ext(r, &EXT_IMG) }
fn es_vid(r: &str) -> bool { tiene_ext(r, &EXT_VID) }
pub fn es_aud(r: &str) -> bool { tiene_ext(r, &EXT_AUD) }
fn es_doc(r: &str) -> bool { tiene_ext(r, &EXT_DOC) }

/// Igual que `encodeURIComponent` de JavaScript.
pub fn codificar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}

/// Dirección de un medio: `/m/` + la ruta relativa a LaunchBox, codificada por tramos.
pub fn url_medio(rel: &str) -> String {
    format!("/m/{}", rel.split('/').map(codificar).collect::<Vec<_>>().join("/"))
}

/// LaunchBox cambia `\ / : * ? " < > | '` por `_` en los nombres de archivo.
pub fn lb_seguro(s: &str) -> String {
    s.chars().map(|c| if "\\/:*?\"<>|'".contains(c) { '_' } else { c }).collect()
}
fn clave(s: &str) -> String { lb_seguro(s).to_lowercase().trim().to_string() }
/// Sin acentos, sin mayúsculas y solo letras y números: «Pokémon: Rojo» = «pokemon rojo».
pub fn flexible(s: &str) -> String {
    s.to_lowercase().nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

fn nombre_base(f: &str) -> &str { f.rsplit(['/', '\\']).next().unwrap_or(f) }

/// Parte de `nombre` antes de la última extensión (`/\.[^.]+$/`).
fn sin_ext(nombre: &str) -> &str {
    match nombre.rfind('.') { Some(i) if i + 1 < nombre.len() => &nombre[..i], _ => nombre }
}

/// Cuántos dígitos (1 a 3) hay al final de `s`, precedidos por `-`: `(dígitos, inicio del guion)`.
fn guion_numero(s: &str) -> Option<(u32, usize)> {
    let b = s.as_bytes();
    let mut i = b.len();
    while i > 0 && b[i - 1].is_ascii_digit() { i -= 1; }
    let d = b.len() - i;
    if (1..=3).contains(&d) && i > 0 && b[i - 1] == b'-' { Some((s[i..].parse().unwrap_or(0), i - 1)) } else { None }
}

/// El título del archivo sin extensión ni el «-01» del final.
fn raiz_de(archivo: &str) -> String {
    let s = sin_ext(nombre_base(archivo));
    match guion_numero(s) { Some((_, i)) => s[..i].to_string(), None => s.to_string() }
}

fn numero_de(archivo: &str) -> u32 {
    let n = nombre_base(archivo);
    match n.rfind('.') {
        Some(i) if i + 1 < n.len() => guion_numero(&n[..i]).map(|(x, _)| x).unwrap_or(0),
        _ => 0,
    }
}

/// Todos los archivos bajo `raiz` (hasta 4 niveles), con rutas relativas separadas por `/`.
pub fn caminar(raiz: &Path) -> Vec<String> {
    let mut out = Vec::new();
    caminar_en(raiz, "", &mut out, 0);
    out
}
fn caminar_en(raiz: &Path, rel: &str, out: &mut Vec<String>, prof: u32) {
    let dir = if rel.is_empty() { raiz.to_path_buf() } else { raiz.join(rel) };
    let Ok(it) = fs::read_dir(&dir) else { return };
    for e in it.flatten() {
        let nombre = e.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() { nombre } else { format!("{rel}/{nombre}") };
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if prof < 4 { caminar_en(raiz, &r, out, prof + 1); }
        } else {
            out.push(r);
        }
    }
}

/// Carpetas de LaunchBox donde puede estar `nombre` («Platforms/Arcade 80's» o «Platforms/Arcade 80_s»).
/// Solo se limpia el último tramo, como hace LaunchBox. Devuelve (ruta relativa a LaunchBox, carpeta).
pub fn carpetas(lb: &Path, base: &str, nombre: &str) -> Vec<(String, PathBuf)> {
    let (cabeza, cola) = match nombre.rfind('/') { Some(i) => (&nombre[..=i], &nombre[i + 1..]), None => ("", nombre) };
    let mut cands = vec![nombre.to_string()];
    let otra = format!("{cabeza}{}", lb_seguro(cola));
    if otra != nombre { cands.push(otra); }
    cands.into_iter()
        .map(|c| (format!("{base}/{c}"), lb.join(base).join(c.replace('/', "\\"))))
        .filter(|(_, d)| d.is_dir())
        .collect()
}

pub struct Item { pub rel: String, pub region: String, pub num: u32 }
type Mapa = HashMap<String, HashMap<String, Vec<usize>>>;

/// Los medios de una plataforma: por tipo («Box - Front», «video»…) y por título (exacto y flexible).
pub struct Indice { items: Vec<Item>, estricto: Mapa, flexible: Mapa }

pub fn indexar(lb: &Path, plataforma: &str) -> Indice {
    let mut idx = Indice { items: Vec::new(), estricto: HashMap::new(), flexible: HashMap::new() };
    let mut agregar = |tipo: &str, rel: String, raiz: &str, region: &str| {
        let n = idx.items.len();
        idx.items.push(Item { num: numero_de(&rel), rel, region: region.to_lowercase() });
        idx.estricto.entry(tipo.to_string()).or_default().entry(clave(raiz)).or_default().push(n);
        idx.flexible.entry(tipo.to_string()).or_default().entry(flexible(raiz)).or_default().push(n);
    };
    for (base_rel, d) in carpetas(lb, "Images", plataforma) {
        for r in caminar(&d) {
            if !es_img(&r) { continue; }
            let partes: Vec<&str> = r.split('/').collect();
            let region = if partes.len() > 2 { partes[1] } else { "" };
            agregar(partes[0], format!("{base_rel}/{r}"), &raiz_de(&r), region);
        }
    }
    for (base, tipo) in [("Videos", "video"), ("Music", "music"), ("Manuals", "manual")] {
        for (base_rel, d) in carpetas(lb, base, plataforma) {
            for r in caminar(&d) {
                let bueno = match tipo { "video" => es_vid(&r), "music" => es_aud(&r), _ => es_doc(&r) };
                if !bueno { continue; }
                let sub = if r.contains('/') { r.split('/').next().unwrap_or("").to_lowercase() } else { String::new() };
                if tipo == "video" && (sub == "marquee" || sub == "theme") { continue; }
                agregar(tipo, format!("{base_rel}/{r}"), &raiz_de(&r), "");
            }
        }
    }
    idx
}

impl Indice {
    fn lista(&self, tipo: &str, clave_t: &str, flex_t: &str) -> Vec<&Item> {
        let por = |m: &Mapa, k: &str| m.get(tipo).and_then(|t| t.get(k)).map(|v| v.iter().map(|&i| &self.items[i]).collect::<Vec<_>>());
        let mut l = por(&self.estricto, clave_t).or_else(|| por(&self.flexible, flex_t)).unwrap_or_default();
        let rango = |r: &str| REGIONES.iter().position(|x| *x == r).unwrap_or(REGIONES.len() - 1);
        l.sort_by(|a, b| rango(&a.region).cmp(&rango(&b.region)).then(a.num.cmp(&b.num)));
        l
    }

    /// Los archivos de un tipo que corresponden a ese título, los mejores primero (por región y número).
    pub fn elegir(&self, tipo: &str, titulo: &str) -> Vec<String> {
        self.lista(tipo, &clave(titulo), &flexible(titulo)).into_iter().map(|i| i.rel.clone()).collect()
    }

    /// Todas las pistas de música de la plataforma (de cualquier juego).
    pub fn todas_las_pistas(&self) -> Vec<String> {
        let Some(t) = self.estricto.get("music") else { return Vec::new() };
        t.values().flat_map(|v| v.iter().map(|&i| self.items[i].rel.clone())).collect()
    }
}

// ---------- Rutas de medios dadas por LaunchBox ----------

fn es_absoluta_win(p: &str) -> bool {
    let b = p.as_bytes();
    matches!(b.first(), Some(b'/') | Some(b'\\')) || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\'))
}

/// (prefijo, tramos) de una ruta absoluta de Windows, con `.` y `..` resueltos.
fn partir_win(p: &str) -> Option<(String, Vec<String>)> {
    let b = p.as_bytes();
    let (pref, partes): (String, Vec<&str>) = if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        (p[..2].to_string(), p[2..].split(['/', '\\']).collect())
    } else if p.starts_with("\\\\") || p.starts_with("//") {
        let mut it = p[2..].split(['/', '\\']).filter(|s| !s.is_empty());
        let (srv, recurso) = (it.next()?, it.next()?);
        (format!("\\\\{srv}\\{recurso}"), it.collect())
    } else {
        return None;
    };
    let mut tramos: Vec<String> = Vec::new();
    for t in partes {
        match t { "" | "." => {} ".." => { tramos.pop(); } _ => tramos.push(t.to_string()) }
    }
    Some((pref, tramos))
}

/// `absToMedia`: la ruta que LaunchBox guarda para un video, música o manual, si está dentro de LaunchBox y existe.
pub fn ruta_a_medio(lb: &str, p: &str) -> Option<String> {
    if p.is_empty() { return None; }
    let abs = es_absoluta_win(p);
    let unida = if abs { p.to_string() } else { format!("{lb}\\{p}") };
    let (pref_a, tr_a) = partir_win(&unida)?;
    let (pref_l, tr_l) = partir_win(lb)?;
    if !pref_a.eq_ignore_ascii_case(&pref_l) || tr_a.len() < tr_l.len() { return None; }
    if !tr_l.iter().zip(&tr_a).all(|(x, y)| x.to_lowercase() == y.to_lowercase()) { return None; }
    let completa = if tr_a.is_empty() { format!("{pref_a}\\") } else { format!("{pref_a}\\{}", tr_a.join("\\")) };
    if !Path::new(&completa).exists() { return None; }
    Some(url_medio(&tr_a[tr_l.len()..].join("/")))
}

/// `mediaFor`: todos los medios de un juego, como los espera la interfaz.
pub fn medios_de(lb: &str, idx: &Indice, g: &Juego) -> Map<String, Value> {
    let (ck, fk) = (clave(&g.titulo), flexible(&g.titulo));
    let mut m = Map::new();
    for (grupo, tipos) in GRUPOS_IMAGEN {
        let todo: Vec<&Item> = tipos.iter().flat_map(|t| idx.lista(t, &ck, &fk)).collect();
        if !todo.is_empty() {
            let n = if grupo == "fanart" || grupo == "shots" { 12 } else { 4 };
            m.insert(grupo.into(), Value::Array(todo.iter().take(n).map(|i| json!(url_medio(&i.rel))).collect()));
        }
    }
    for (campo, ruta, tipo) in [("video", &g.video, "video"), ("music", &g.musica, "music"), ("manual", &g.manual, "manual")] {
        let propia = if ruta.is_empty() { None } else { ruta_a_medio(lb, ruta) };
        let hallada = propia.or_else(|| idx.lista(tipo, &ck, &fk).first().map(|i| url_medio(&i.rel)));
        if let Some(u) = hallada { m.insert(campo.into(), Value::String(u)); }
    }
    m
}

// ---------- Plataformas y categorías ----------

/// Logo, equipo, banner, fondos y video de una plataforma (`platformMedia`).
pub fn medios_plataforma(lb: &Path, nombre: &str) -> Value {
    let tipos = [("logo", "Clear Logo"), ("device", "Device"), ("banner", "Banner"), ("fanart", "Fanart")];
    let mut m: Vec<(&str, Vec<String>)> = Vec::new();
    for (base_rel, d) in carpetas(lb, "Images", &format!("Platforms/{nombre}")) {
        for r in caminar(&d) {
            if !es_img(&r) { continue; }
            let t = r.split('/').next().unwrap_or("");
            for (k, v) in tipos {
                if t == v {
                    let url = url_medio(&format!("{base_rel}/{r}"));
                    match m.iter_mut().find(|(c, _)| *c == k) { Some((_, l)) => l.push(url), None => m.push((k, vec![url])) }
                }
            }
        }
    }
    let mut video: Option<String> = None;
    let buscado = flexible(nombre);
    for (base_rel, d) in carpetas(lb, "Videos", "Platforms") {
        for r in caminar(&d) {
            if es_vid(&r) && flexible(&raiz_de(&r)) == buscado { video = Some(url_medio(&format!("{base_rel}/{r}"))); break; }
        }
    }
    let mut out = Map::new();
    for (k, l) in m {
        out.insert(k.into(), if k == "fanart" { json!(l.into_iter().take(8).collect::<Vec<_>>()) } else { json!(l[0]) });
    }
    if let Some(v) = video { out.insert("video".into(), json!(v)); }
    Value::Object(out)
}

/// El video de una categoría de plataformas («Consolas», «Arcade»…).
pub fn video_categoria(lb: &Path, nombre: &str) -> Option<String> {
    let buscado = flexible(nombre);
    for (base_rel, d) in carpetas(lb, "Videos", "Platform Categories") {
        for r in caminar(&d) {
            if es_vid(&r) && flexible(&raiz_de(&r)) == buscado { return Some(url_medio(&format!("{base_rel}/{r}"))); }
        }
    }
    None
}

/// Música de fondo que el usuario puso en `Music/Background/<sub>`, como rutas relativas a LaunchBox.
pub fn musica_de_fondo(lb: &Path, sub: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (base_rel, d) in carpetas(lb, "Music", &format!("Background/{sub}")) {
        for r in caminar(&d) { if es_aud(&r) { out.push(format!("{base_rel}/{r}")); } }
    }
    out
}

/// Paquetes de efectos de LaunchBox (`Sounds/<nombre>/{Back,Move,Select,Startup}`).
pub fn paquetes_de_sonido(lb: &Path) -> Value {
    let mut out = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(it) = fs::read_dir(lb.join("Sounds")) {
        for e in it.flatten() { if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { dirs.push(e.file_name().to_string_lossy().into_owned()); } }
    }
    for nombre in dirs {
        let base = lb.join("Sounds").join(&nombre);
        let mut files: Vec<(String, Vec<Value>)> = Vec::new();
        for r in caminar(&base) {
            if !es_aud(&r) { continue; }
            let primero = r.split('/').next().unwrap_or("");
            let k = sin_ext(primero).to_lowercase();
            if ["back", "move", "select", "startup"].contains(&k.as_str()) {
                let u = json!(url_medio(&format!("Sounds/{nombre}/{r}")));
                match files.iter_mut().find(|(c, _)| *c == k) { Some((_, l)) => l.push(u), None => files.push((k, vec![u])) }
            }
        }
        let tiene = |c: &str| files.iter().any(|(k, _)| k == c);
        if tiene("move") && tiene("select") {
            let mut f = Map::new();
            for (k, l) in files { f.insert(k, Value::Array(l)); }
            out.push(json!({ "id": format!("lb:{nombre}"), "name": nombre, "files": Value::Object(f) }));
        }
    }
    json!({ "packs": out })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_de_lb() {
        assert_eq!(raiz_de("Box - Front/Super Mario-01.png"), "Super Mario");
        assert_eq!(raiz_de("a.b-12.png"), "a.b");
        assert_eq!(raiz_de("x-1234.png"), "x-1234");
        assert_eq!(raiz_de("sin extension"), "sin extension");
        assert_eq!(numero_de("Box - Front/Zelda-07.jpg"), 7);
        assert_eq!(numero_de("Zelda.jpg"), 0);
        assert_eq!(numero_de("x-1234.png"), 0);
        assert_eq!(lb_seguro("Zelda: Link's Awakening"), "Zelda_ Link_s Awakening");
        assert_eq!(flexible("Pokémon: Rojo!"), "pokemonrojo");
        assert_eq!(codificar("a b/ñ'"), "a%20b%2F%C3%B1'");
        assert_eq!(url_medio("Images/Arcade 80's/x y.png"), "/m/Images/Arcade%2080's/x%20y.png");
    }

    #[test]
    fn rutas_de_windows() {
        assert!(es_absoluta_win("H:\\Juegos\\x.mp4") && es_absoluta_win("\\\\srv\\c") && es_absoluta_win("/x"));
        assert!(!es_absoluta_win("Videos\\x.mp4") && !es_absoluta_win("C:x"));
        let (p, t) = partir_win("E:\\LaunchBox\\Videos\\..\\Images\\.\\a.png").unwrap();
        assert_eq!((p.as_str(), t.join("/")), ("E:", "LaunchBox/Images/a.png".to_string()));
    }
}
