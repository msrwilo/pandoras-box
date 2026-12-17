// Logos de las desarrolladoras: LaunchBox no los tiene, así que Pandora los busca una vez en Wikidata (propiedad
// «logotipo», P154) y, si no, en Wikipedia; los guarda en datos/logos/desarrolladoras. Si pones tu propia imagen ahí
// (mismo nombre de la empresa, .png/.svg/.jpg/.webp), se usa la tuya. Hace lo que hacía lib/logos.js.
use crate::medios::codificar;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const EXT: [&str; 5] = [".png", ".svg", ".webp", ".jpg", ".jpeg"];
const UA: &str = "PandorasBox/1.0 (https://github.com/msrwilo/pandoras-box; frontend personal para LaunchBox)";
// Tipos de entidad que cuentan como empresa de videojuegos (desarrolladora, editora, empresa, estudio…).
const EMPRESA: [&str; 11] = ["Q210167", "Q1137109", "Q4830453", "Q783794", "Q6881511", "Q891723", "Q18388277", "Q1589009", "Q43229", "Q2085381", "Q161726"];
const WP: &str = "https://en.wikipedia.org/w/api.php?";

fn bloqueo<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn re(p: &str) -> Regex { Regex::new(p).expect("patrón de logos.rs") }

/// Nombre de archivo de una empresa: sin `\ / : * ? " < > |`.
pub fn seguro(nombre: &str) -> String {
    nombre.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>().trim().to_string()
}

// ---------- Cuándo un nombre es el de la empresa ----------

fn nfd(s: &str) -> String { unicode_normalization::UnicodeNormalization::nfd(s).collect() }

fn palabras_sueltas() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"^(?:inc|ltd|co|corp|corporation|llc|the|kk|gmbh|sa|plc|limited|company)$"))
}

/// Reglas estrictas (nov 2026): el nombre encontrado tiene que ser el de la empresa, completo. Antes bastaba la
/// primera palabra y salían logos ajenos (ITL → Infosys, Imagineering → Disney, SIMS → Wiktionary, Code Monkeys → la serie).
pub fn norm(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let parentesis = R.get_or_init(|| re(r"\(.*?\)"));
    let sin_marcas: String = nfd(&s.to_lowercase()).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    let sin_parentesis = parentesis.replace_all(&sin_marcas, " ");
    let solo: String = sin_parentesis.chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ' { c } else { ' ' }).collect();
    solo.split_whitespace().filter(|w| !palabras_sueltas().is_match(w)).collect::<Vec<_>>().join(" ")
}

pub fn mismo_nombre(a: &str, b: &str) -> bool {
    let (x, y) = (norm(a), norm(b));
    !x.is_empty() && (x == y
        || x == format!("{y} games") || y == format!("{x} games")
        || x == format!("{y} software") || y == format!("{x} software")
        || x == format!("{y} entertainment") || y == format!("{x} entertainment"))
}

// Palabras de la empresa que deben aparecer en el título del artículo o en el nombre del logo.
fn palabras(nombre: &str) -> Vec<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let vacias = R.get_or_init(|| re(r"^(?:inc|ltd|co|corp|llc|the|games|game|soft|software|entertainment|studio|studios)$"));
    let solo: String = nfd(&nombre.to_lowercase()).chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ' { c } else { ' ' }).collect();
    solo.split_whitespace().filter(|w| w.chars().count() > 1 && !vacias.is_match(w)).map(String::from).collect()
}

fn menciona(texto: &str, nombre: &str) -> bool {
    let t: String = nfd(&texto.to_lowercase()).chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect();
    let w = palabras(nombre);
    w.is_empty() || t.contains(&w[0])
}

fn re_empresa() -> &'static Regex {
    static A: OnceLock<Regex> = OnceLock::new();
    A.get_or_init(|| re(r"(?i)company|developer|publisher|studio|corporation|manufacturer|subsidiary|division|firm|conglomerate|maker"))
}
fn re_otra_cosa() -> &'static Regex {
    static B: OnceLock<Regex> = OnceLock::new();
    B.get_or_init(|| re(r"(?i)television|tv series|sitcom|film|band|album|song|novel|comic|character|wiktionary|disambiguation|person|footballer|politician"))
}
/// La descripción corta de Wikipedia debe decir que es una empresa (y no una serie, una película, un grupo…).
pub fn describe_empresa(d: &str) -> bool { re_empresa().is_match(d) }
pub fn parece_de_otra_cosa(d: &str) -> bool { re_otra_cosa().is_match(d) }
fn es_empresa_la_descripcion(d: &str) -> bool { describe_empresa(d) && !parece_de_otra_cosa(d) }
pub fn archivo_malo(f: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"(?i)commons|wiki|wikt|ambox|edit|question|flag|symbol|icon|padlock|portal|stub")).is_match(f)
}

// ---------- Red ----------

#[derive(Debug)]
pub enum ErrHttp { Estado(u16), Red(String), Otro(String) }
impl ErrHttp {
    fn es_red(&self) -> bool { matches!(self, ErrHttp::Red(_)) }
    fn es_429(&self) -> bool { matches!(self, ErrHttp::Estado(429)) }
    fn texto(&self) -> String { match self { ErrHttp::Estado(c) => format!("HTTP {c}"), ErrHttp::Red(m) | ErrHttp::Otro(m) => m.clone() } }
}

fn agente() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
        let cfg = ureq::Agent::config_builder()
            .tls_config(tls)
            .user_agent(UA)
            .timeout_global(Some(Duration::from_secs(20)))
            .max_redirects(5)
            .build();
        ureq::Agent::new_with_config(cfg)
    })
}

/// Pide una dirección. Devuelve el contenido y su tipo (`Content-Type`).
fn pedir(url: &str, json: bool) -> Result<(Vec<u8>, String), ErrHttp> {
    let mut r = agente().get(url).header("Accept", if json { "application/json" } else { "image/*" }).call().map_err(|e| match e {
        ureq::Error::StatusCode(c) => ErrHttp::Estado(c),
        otro => ErrHttp::Red(otro.to_string()),
    })?;
    if r.status().as_u16() != 200 { return Err(ErrHttp::Estado(r.status().as_u16())); }
    let tipo = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let cuerpo = r.body_mut().with_config().limit(30_000_000).read_to_vec().map_err(|e| ErrHttp::Red(e.to_string()))?;
    Ok((cuerpo, tipo))
}

fn pedir_json(url: &str) -> Result<Value, ErrHttp> {
    let (b, _) = pedir(url, true)?;
    serde_json::from_slice(&b).map_err(|e| ErrHttp::Otro(e.to_string()))
}

/// `k=valor&…` con `encodeURIComponent`.
fn consulta(pares: &[(&str, &str)]) -> String {
    pares.iter().map(|(k, v)| format!("{k}={}", codificar(v))).collect::<Vec<_>>().join("&")
}

/// `Object.values(o)` de JavaScript: primero las claves que son índices (en orden numérico), luego las demás.
fn valores_js(o: &Map<String, Value>) -> Vec<&Value> {
    let mut con_indice: Vec<(u32, &Value)> = Vec::new();
    let mut resto: Vec<&Value> = Vec::new();
    for (k, v) in o {
        match k.parse::<u32>() { Ok(n) if n.to_string() == *k && n != u32::MAX => con_indice.push((n, v)), _ => resto.push(v) }
    }
    con_indice.sort_by_key(|x| x.0);
    con_indice.into_iter().map(|x| x.1).chain(resto).collect()
}

fn texto<'a>(v: &'a Value, clave: &str) -> &'a str { v.get(clave).and_then(Value::as_str).unwrap_or("") }
fn lista<'a>(v: Option<&'a Value>) -> &'a [Value] { v.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) }

/// Lo que encontró una fuente: un archivo de Wikimedia (`archivo`) o una dirección directa (`url`).
struct Golpe { url: Option<String>, archivo: String, pagina: String }

// 1) Wikidata: propiedad «logotipo» (P154). Son logos libres, en Wikimedia Commons.
fn de_wikidata(nombre: &str) -> Result<Option<Golpe>, ErrHttp> {
    let s = pedir_json(&format!("https://www.wikidata.org/w/api.php?{}", consulta(&[
        ("action", "wbsearchentities"), ("search", nombre), ("language", "en"), ("type", "item"), ("limit", "7"), ("format", "json")])))?;
    let ids: Vec<String> = lista(s.get("search")).iter().filter(|x| {
        mismo_nombre(texto(x, "label"), nombre)
            || lista(x.get("aliases")).iter().any(|a| a.as_str().is_some_and(|a| mismo_nombre(a, nombre)))
            || x.get("match").and_then(|m| m.get("text")).and_then(Value::as_str).is_some_and(|t| !t.is_empty() && mismo_nombre(t, nombre))
    }).filter_map(|x| x.get("id").and_then(Value::as_str).map(String::from)).collect();
    if ids.is_empty() { return Ok(None); }
    let e = pedir_json(&format!("https://www.wikidata.org/w/api.php?{}", consulta(&[
        ("action", "wbgetentities"), ("ids", &ids.join("|")), ("props", "claims"), ("format", "json")])))?;
    for id in &ids {
        let c = e.get("entities").and_then(|x| x.get(id)).and_then(|x| x.get("claims"));
        let logo = c.and_then(|c| c.get("P154")).and_then(|p| p.get(0)).and_then(|p| p.get("mainsnak")).and_then(|p| p.get("datavalue"))
            .and_then(|p| p.get("value")).and_then(Value::as_str).filter(|l| !l.is_empty());
        let tipos: Vec<&str> = lista(c.and_then(|c| c.get("P31"))).iter()
            .filter_map(|x| x.get("mainsnak").and_then(|m| m.get("datavalue")).and_then(|d| d.get("value")).and_then(|v| v.get("id")).and_then(Value::as_str)).collect();
        if let Some(l) = logo { if tipos.iter().any(|t| EMPRESA.contains(t)) { return Ok(Some(Golpe { url: None, archivo: l.to_string(), pagina: String::new() })); } }
    }
    Ok(None)
}

fn buscar_en_wikipedia(nombre: &str, limite: &str) -> Result<Value, ErrHttp> {
    pedir_json(&format!("{WP}{}", consulta(&[
        ("action", "query"), ("list", "search"), ("srsearch", &format!("{nombre} video game company")), ("srlimit", limite), ("format", "json")])))
}

// 2) Wikipedia: la imagen principal del artículo de la empresa (casi siempre su logo). Muchos logos de empresas no son
//    libres y solo están en la Wikipedia en inglés: por eso pilicense=any.
fn de_wikipedia_pagina(nombre: &str) -> Result<Option<Golpe>, ErrHttp> {
    let s = buscar_en_wikipedia(nombre, "4")?;
    let titulos: Vec<String> = lista(s.get("query").and_then(|q| q.get("search"))).iter()
        .map(|x| texto(x, "title").to_string()).filter(|t| mismo_nombre(t, nombre)).collect();
    if titulos.is_empty() { return Ok(None); }
    let r = pedir_json(&format!("{WP}{}", consulta(&[
        ("action", "query"), ("titles", &titulos.join("|")), ("redirects", "1"), ("prop", "pageimages|pageprops"), ("piprop", "thumbnail|name"),
        ("pithumbsize", "512"), ("pilicense", "any"), ("format", "json")])))?;
    let paginas = r.get("query").and_then(|q| q.get("pages")).and_then(Value::as_object).map(valores_js).unwrap_or_default();
    let es_empresa = |p: &Value| es_empresa_la_descripcion(p.get("pageprops").map(|x| texto(x, "wikibase-shortdesc")).unwrap_or(""));
    let mut paginas: Vec<&Value> = paginas.into_iter().filter(|p| p.get("pageprops").and_then(|x| x.get("disambiguation")).is_none() && es_empresa(p)).collect();
    let indice = |p: &Value| titulos.iter().position(|t| t == texto(p, "title")).map(|i| i as i64).unwrap_or(-1);
    paginas.sort_by_key(|p| indice(p));
    static LOGO: OnceLock<Regex> = OnceLock::new();
    static SVG: OnceLock<Regex> = OnceLock::new();
    let logo = LOGO.get_or_init(|| re(r"(?i)logo|wordmark"));
    let svg = SVG.get_or_init(|| re(r"(?i)\.svg$"));
    for p in paginas {
        let img = texto(p, "pageimage");
        let url = p.get("thumbnail").map(|t| texto(t, "source")).unwrap_or("");
        if !url.is_empty() && !archivo_malo(img) && (logo.is_match(img) || svg.is_match(img)) {
            return Ok(Some(Golpe { url: Some(url.to_string()), archivo: img.to_string(), pagina: texto(p, "title").to_string() }));
        }
    }
    Ok(None)
}

// 3) Wikipedia: cualquier imagen del artículo cuyo nombre diga «logo».
fn de_wikipedia_imagenes(nombre: &str) -> Result<Option<Golpe>, ErrHttp> {
    let s = buscar_en_wikipedia(nombre, "3")?;
    let titulo = lista(s.get("query").and_then(|q| q.get("search"))).iter().map(|x| texto(x, "title")).find(|t| mismo_nombre(t, nombre));
    let Some(titulo) = titulo else { return Ok(None) };
    let im = pedir_json(&format!("{WP}{}", consulta(&[
        ("action", "query"), ("prop", "images|pageprops"), ("titles", titulo), ("imlimit", "100"), ("format", "json")])))?;
    let pagina = im.get("query").and_then(|q| q.get("pages")).and_then(Value::as_object).map(valores_js).and_then(|v| v.first().copied());
    let d = pagina.and_then(|p| p.get("pageprops")).map(|x| texto(x, "wikibase-shortdesc")).unwrap_or("");
    if !es_empresa_la_descripcion(d) { return Ok(None); }
    static LOGO: OnceLock<Regex> = OnceLock::new();
    let logo = LOGO.get_or_init(|| re(r"(?i)logo"));
    let archivos: Vec<&str> = lista(pagina.and_then(|p| p.get("images"))).iter()
        .map(|i| texto(i, "title")).filter(|t| logo.is_match(t) && !archivo_malo(t.strip_prefix("File:").unwrap_or(t))).collect();
    // solo un logo que lleve el nombre de la empresa
    Ok(archivos.into_iter().find(|f| menciona(f, nombre)).map(|f| Golpe { url: None, archivo: f.strip_prefix("File:").unwrap_or(f).to_string(), pagina: titulo.to_string() }))
}

/// Descarga un archivo de Wikimedia como PNG de 512 px. La Wikipedia en inglés sirve tanto sus archivos propios como los
/// de Commons, así que se prueba ahí si Commons no lo tiene.
fn descargar(g: &Golpe) -> Result<(Vec<u8>, String), ErrHttp> {
    if let Some(u) = &g.url { return pedir(u, false); }
    let f = codificar(&g.archivo.replace(' ', "_"));
    match pedir(&format!("https://commons.wikimedia.org/wiki/Special:FilePath/{f}?width=512"), false) {
        Err(ErrHttp::Estado(404)) => {}
        otro => return otro,
    }
    pedir(&format!("https://en.wikipedia.org/wiki/Special:FilePath/{f}?width=512"), false)
}

// ---------- Los logos de Pandora ----------

struct Dentro {
    /// nombre -> archivo (o `None` si ya se buscó sin éxito)
    conocidos: Mutex<HashMap<String, Option<String>>>,
    cola: Mutex<Vec<String>>,
    ocupado: AtomicBool,
    log: Box<dyn Fn(&str) + Send + Sync>,
}

#[derive(Clone)]
pub struct Logos {
    pub dir: PathBuf,
    datos: PathBuf,
    d: Arc<Dentro>,
}

impl Logos {
    pub fn nuevo(datos: &Path, log: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Logos {
            dir: datos.join("logos").join("desarrolladoras"), datos: datos.to_path_buf(),
            d: Arc::new(Dentro { conocidos: Mutex::new(HashMap::new()), cola: Mutex::new(Vec::new()), ocupado: AtomicBool::new(false), log: Box::new(log) }),
        }
    }

    fn log(&self, m: &str) { (self.d.log)(m) }

    /// `Some(Some(archivo))` si hay logo, `Some(None)` si ya se buscó y no hay, `None` si aún no se ha buscado.
    fn buscar(&self, nombre: &str) -> Option<Option<String>> {
        let mut c = bloqueo(&self.d.conocidos);
        if let Some(v) = c.get(nombre) { return Some(v.clone()); }
        let base = self.dir.join(seguro(nombre)).to_string_lossy().into_owned();
        for e in EXT {
            let f = format!("{base}{e}");
            if Path::new(&f).exists() {
                let archivo = Path::new(&f).file_name().map(|n| n.to_string_lossy().into_owned());
                c.insert(nombre.to_string(), archivo.clone());
                return Some(archivo);
            }
        }
        if Path::new(&format!("{base}.none")).exists() { c.insert(nombre.to_string(), None); return Some(None); }
        None
    }

    /// Dirección del logo (`/dl/archivo?v=fecha`), o `None` si no hay.
    pub fn url(&self, nombre: &str) -> Option<String> {
        let f = self.buscar(nombre)??;
        let v = std::fs::metadata(self.dir.join(&f)).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| (d.as_nanos() as f64 / 1e6 + 0.5).floor() as i64).unwrap_or(0);
        Some(format!("/dl/{}?v={v}", codificar(&f)))
    }

    fn manifiesto(&self) -> Map<String, Value> {
        match crate::datos::leer_json(&self.dir.join("origen.json")) { Some(Value::Object(m)) => m, _ => Map::new() }
    }

    /// De dónde salió el logo (el registro `origen.json` que escribe el buscador); `Null` si lo puso una persona.
    pub fn origen(&self, nombre: &str) -> Value { self.manifiesto().get(nombre).cloned().unwrap_or(Value::Null) }

    fn anotar(&self, nombre: &str, info: Option<Value>) {
        let mut m = self.manifiesto();
        match info { Some(i) => { m.insert(nombre.to_string(), i); } None => { m.shift_remove(nombre); } }
        let _ = crate::datos::escribir_json(&self.dir.join("origen.json"), &Value::Object(m), 1);
    }

    fn marcar_sin_logo(&self, nombre: &str) {
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(self.dir.join(format!("{}.none", seguro(nombre))), "");
        bloqueo(&self.d.conocidos).insert(nombre.to_string(), None);
    }

    /// Nunca se borra un logo: se manda a datos/logos/papelera.
    fn a_la_papelera(&self, nombre: &str) {
        if let Some(Some(f)) = self.buscar(nombre) {
            let papelera = self.datos.join("logos").join("papelera");
            let _ = std::fs::create_dir_all(&papelera);
            let mut destino = papelera.join(&f);
            if destino.exists() { destino = papelera.join(format!("{}-{f}", chrono::Utc::now().timestamp_millis())); }
            let _ = std::fs::rename(self.dir.join(&f), destino);
        }
        let _ = std::fs::remove_file(self.dir.join(format!("{}.none", seguro(nombre))));
        bloqueo(&self.d.conocidos).remove(nombre);
        self.anotar(nombre, None);
    }

    fn buscar_uno(&self, nombre: &str) -> Result<(), ErrHttp> {
        let mut ultimo_error: Option<ErrHttp> = None;
        let mut intentos = 0;
        type Fuente = fn(&str) -> Result<Option<Golpe>, ErrHttp>;
        let fuentes: [(&str, Fuente); 3] = [("Wikidata", de_wikidata), ("Wikipedia", de_wikipedia_pagina), ("Wikipedia", de_wikipedia_imagenes)];
        for (como, fuente) in fuentes {
            let golpe = match fuente(nombre) {
                Ok(g) => { intentos += 1; g }
                Err(e) => { if e.es_red() || e.es_429() { return Err(e); } ultimo_error = Some(e); continue; }
            };
            let Some(golpe) = golpe else { continue };
            let (cuerpo, tipo) = match descargar(&golpe) {
                Ok(x) => x,
                Err(e) => {
                    if e.es_red() || e.es_429() { return Err(e); }
                    self.log(&format!("Logo de {nombre}: {} no se pudo bajar ({}); pruebo otra fuente", golpe.archivo, e.texto()));
                    ultimo_error = Some(e);
                    continue;
                }
            };
            if !tipo.contains("image/") || cuerpo.len() < 200 { continue; }
            let _ = std::fs::create_dir_all(&self.dir);
            let ext = if tipo.contains("svg") { ".svg" } else if tipo.contains("jpeg") || tipo.contains("jpg") { ".jpg" } else if tipo.contains("webp") { ".webp" } else { ".png" };
            let archivo = format!("{}{ext}", seguro(nombre));
            let _ = std::fs::write(self.dir.join(&archivo), cuerpo);
            bloqueo(&self.d.conocidos).insert(nombre.to_string(), Some(archivo));
            self.anotar(nombre, Some(json!({ "fuente": como, "archivo": golpe.archivo, "pagina": golpe.pagina, "fecha": chrono::Utc::now().format("%Y-%m-%d").to_string() })));
            self.log(&format!("Logo de {nombre}: {} ({como})", if golpe.archivo.is_empty() { "imagen del artículo" } else { &golpe.archivo }));
            return Ok(());
        }
        // Ninguna fuente respondió (por ejemplo, todas fallaron con error del servidor): se reintenta otro día.
        if intentos == 0 { if let Some(e) = ultimo_error { return Err(e); } }
        self.marcar_sin_logo(nombre);
        self.log(&format!("Logo de {nombre}: no encontrado"));
        Ok(())
    }

    /// El trabajo en segundo plano: una consulta por segundo, sin prisa (es un servicio gratuito).
    fn bombear(&self) {
        let (mut encontrados, mut faltan) = (0, 0);
        loop {
            let Some(nombre) = bloqueo(&self.d.cola).first().cloned() else { break };
            if self.buscar(&nombre).is_some() { self.quitar_primero(&nombre); continue; }
            match self.buscar_uno(&nombre) {
                Ok(()) => {
                    self.quitar_primero(&nombre);
                    if matches!(self.buscar(&nombre), Some(Some(_))) { encontrados += 1; } else { faltan += 1; }
                }
                Err(e) if e.es_429() => {
                    self.log("Wikimedia pide esperar (demasiadas consultas); sigo en un minuto.");
                    std::thread::sleep(Duration::from_secs(60));
                    continue;
                }
                Err(e) if e.es_red() => {
                    self.log(&format!("Logo de {nombre}: {}. Sin conexión con Wikidata/Wikipedia: los logos que faltan se buscarán la próxima vez.", e.texto()));
                    bloqueo(&self.d.cola).clear();
                    break;
                }
                Err(e) => { self.log(&format!("Logo de {nombre}: {}", e.texto())); self.quitar_primero(&nombre); } // otro error: se pasa a la siguiente
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if encontrados > 0 || faltan > 0 { self.log(&format!("Logos de desarrolladoras: {encontrados} encontrados, {faltan} sin logo.")); }
        self.d.ocupado.store(false, Ordering::SeqCst);
    }

    /// `queue.shift()`: quita el primero de la cola si sigue siendo ese.
    fn quitar_primero(&self, nombre: &str) {
        let mut c = bloqueo(&self.d.cola);
        if c.first().is_some_and(|n| n == nombre) { c.remove(0); }
    }

    fn arrancar(&self) {
        if self.d.ocupado.swap(true, Ordering::SeqCst) { return; }
        let me = self.clone();
        std::thread::spawn(move || me.bombear());
    }

    /// Pone en cola las que aún no tienen logo (no repite las que ya se buscaron).
    pub fn quiero(&self, nombres: Vec<String>) {
        {
            let mut c = bloqueo(&self.d.cola);
            for n in nombres { if self.buscar(&n).is_none() && !c.contains(&n) { c.push(n); } }
        }
        self.arrancar();
    }

    /// Vuelve a buscar las que se buscaron sin éxito.
    pub fn reintentar(&self) {
        let sin: Vec<String> = bloqueo(&self.d.conocidos).iter().filter(|(_, v)| v.is_none()).map(|(k, _)| k.clone()).collect();
        for k in sin {
            bloqueo(&self.d.conocidos).remove(&k);
            let _ = std::fs::remove_file(self.dir.join(format!("{}.none", seguro(&k))));
        }
    }

    /// Olvida lo que sabía (al borrar los logos desde Ajustes).
    pub fn olvidar(&self) { bloqueo(&self.d.conocidos).clear(); bloqueo(&self.d.cola).clear(); }

    /// Desde la pantalla de desarrolladoras: quitar un logo equivocado (nunca se borra: va a logos/papelera).
    pub fn quitar(&self, nombre: &str) {
        self.a_la_papelera(nombre);
        self.marcar_sin_logo(nombre);
        self.log(&format!("Logo de {nombre}: quitado a mano (está en logos/papelera)"));
    }

    /// Buscarlo de nuevo con las reglas actuales.
    pub fn investigar(&self, nombre: &str) {
        self.a_la_papelera(nombre);
        {
            let mut c = bloqueo(&self.d.cola);
            c.retain(|n| n != nombre);
            c.insert(0, nombre.to_string());
        }
        self.log(&format!("Logo de {nombre}: se busca de nuevo"));
        self.arrancar();
    }

    pub fn pendientes(&self) -> usize { bloqueo(&self.d.cola).len() + usize::from(self.d.ocupado.load(Ordering::SeqCst)) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_tiene_que_ser_el_de_la_empresa() {
        assert!(mismo_nombre("Tose (company)", "TOSE"));
        assert!(mismo_nombre("Bandai Namco Entertainment", "Bandai Namco"));
        assert!(!mismo_nombre("Infosys", "ITL"));
        assert!(!mismo_nombre("Walt Disney Imagineering", "Imagineering"));
        assert!(parece_de_otra_cosa("American adult animated sitcom"));
        assert!(describe_empresa("Japanese video game developer"));
        assert!(archivo_malo("Wiktionary-logo-en-v2.svg"));
    }

    #[test]
    fn nombres_y_palabras() {
        assert_eq!(norm("Capcom Co., Ltd."), "capcom");
        assert_eq!(norm("Éléphant Games (Japan)"), "elephant games");
        assert!(mismo_nombre("Rare Software", "Rare"));
        assert!(!mismo_nombre("", ""));
        assert!(menciona("Rare Logo 2015.svg", "Rare"));
        assert!(!menciona("Disney logo.svg", "Imagineering"));
        assert_eq!(seguro(" A/B:C? "), "A_B_C_");
        assert_eq!(consulta(&[("a", "x y"), ("b", "ñ")]), "a=x%20y&b=%C3%B1");
    }

    #[test]
    fn valores_en_el_orden_de_javascript() {
        let o: Map<String, Value> = serde_json::from_str(r#"{"-1": 0, "20": 1, "3": 2, "x": 3}"#).unwrap();
        let v: Vec<i64> = valores_js(&o).iter().map(|x| x.as_i64().unwrap()).collect();
        assert_eq!(v, vec![2, 1, 0, 3]);
    }

    #[test]
    fn logos_del_usuario_y_papelera() {
        let tmp = std::env::temp_dir().join(format!("pandora-logos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let l = Logos::nuevo(&tmp, |_| {});
        std::fs::create_dir_all(&l.dir).unwrap();
        std::fs::write(l.dir.join("Capcom.png"), "x").unwrap();
        std::fs::write(l.dir.join("Nadie.none"), "").unwrap();
        assert!(l.url("Capcom").unwrap().starts_with("/dl/Capcom.png?v="));
        assert!(l.url("Nadie").is_none());
        assert!(l.buscar("Nadie").is_some() && l.buscar("Otra").is_none());
        // Quitar manda el archivo a la papelera y deja la marca «sin logo».
        l.quitar("Capcom");
        assert!(l.url("Capcom").is_none());
        assert!(tmp.join("logos").join("papelera").join("Capcom.png").exists());
        assert!(l.dir.join("Capcom.none").exists());
        // Reintentar olvida las marcas.
        l.reintentar();
        assert!(!l.dir.join("Capcom.none").exists() && l.buscar("Capcom").is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
