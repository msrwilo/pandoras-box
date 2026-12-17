// Servidor local (127.0.0.1, puerto libre). Mismas rutas y respuestas que server.js, para que la interfaz
// (public/) no note el cambio. Etapa 4: biblioteca, juegos, medios, datos propios y archivos.
// Etapa 5: el lanzador de juegos (lanzador.rs). Los recomendados y la búsqueda de logos llegan en la 6.
use crate::biblioteca::{Biblioteca, CachePlat, Propios};
use crate::datos::{self, Rutas};
use crate::logos::Logos;
use crate::lanzador::{self, Lanzador};
use crate::{archivos, medios};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use percent_encoding::percent_decode_str;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, Instant};

pub struct Estado {
    pub rutas: Rutas,
    pub lb: RwLock<String>,
    pub lib: RwLock<Arc<Biblioteca>>,
    pub favoritos: Mutex<Map<String, Value>>,
    pub stats: Mutex<Map<String, Value>>,
    pub cache_plat: Mutex<Option<CachePlat>>,
    pub logos: Logos,
    pub lanzador: Lanzador,
    /// Sube cada vez que cambian favoritos o partidas (los recomendados se recalculan; etapa 6).
    pub recs_ver: AtomicU64,
    /// Avisos a la ventana: `game-start`, `game-window` (minimizarse) y `game-end` (volver al frente).
    pub avisos: OnceLock<Box<dyn Fn(&str) + Send + Sync>>,
    /// Corre algo en el hilo de la ventana (Windows solo deja tomar el primer plano desde ahí).
    pub en_ventana: OnceLock<Box<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>>,
    inicio: Instant,
}
pub type Comun = Arc<Estado>;

fn bloqueo<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

fn leer_mapa(p: &Path) -> Map<String, Value> {
    match datos::leer_json(p) { Some(Value::Object(m)) => m, _ => Map::new() }
}

impl Estado {
    pub fn nuevo(rutas: Rutas) -> Comun {
        let mut lb = datos::launchbox_configurado(&rutas);
        // Sin LaunchBox válido, la interfaz muestra la bienvenida con los que encontró.
        // Nunca se elige sola una biblioteca: una copia compartida no debe abrir la de otra persona.
        if !datos::es_launchbox(&lb) {
            lb.clear();
            let hallados = datos::buscar_launchbox();
            if !hallados.is_empty() {
                datos::registrar(&rutas, &format!("LaunchBox encontrado (falta confirmarlo): {}", hallados.join(", ")));
            }
        }
        Arc::new(Estado {
            favoritos: Mutex::new(leer_mapa(&rutas.favoritos())),
            stats: Mutex::new(leer_mapa(&rutas.estadisticas())),
            logos: Logos::nuevo(&rutas.datos),
            lib: RwLock::new(Arc::new(Biblioteca::vacia(&lb))),
            cache_plat: Mutex::new(None),
            lanzador: Lanzador::default(),
            recs_ver: AtomicU64::new(0),
            avisos: OnceLock::new(),
            en_ventana: OnceLock::new(),
            lb: RwLock::new(lb),
            rutas,
            inicio: Instant::now(),
        })
    }

    pub fn lb(&self) -> String { self.lb.read().map(|s| s.clone()).unwrap_or_default() }
    pub fn log(&self, msg: &str) { datos::registrar(&self.rutas, msg) }
    pub fn avisar(&self, evento: &str) { if let Some(f) = self.avisos.get() { f(evento) } }
    /// Corre `f` en el hilo de la ventana y espera su resultado (hasta 2 s). Sin ventana, aquí mismo.
    pub fn en_hilo_de_ventana<R: Send + 'static>(&self, f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
        let Some(correr) = self.en_ventana.get() else { return Some(f()) };
        let (tx, rx) = std::sync::mpsc::channel();
        correr(Box::new(move || { let _ = tx.send(f()); }));
        rx.recv_timeout(Duration::from_secs(2)).ok()
    }
    pub fn biblioteca(&self) -> Arc<Biblioteca> { self.lib.read().map(|l| l.clone()).unwrap_or_else(|e| e.into_inner().clone()) }

    /// `loadLibrary`: vuelve a leer LaunchBox.
    pub fn cargar_biblioteca(&self) {
        let t0 = Instant::now();
        let lb = self.lb();
        let nueva = Arc::new(Biblioteca::cargar(&lb));
        if !nueva.vacia { self.lanzador.cargar(self, &lb); }
        if !nueva.vacia {
            self.log(&format!(
                "Biblioteca: {} juegos en {} plataformas ({} ms; Pandora lleva {} ms abierta)",
                nueva.juegos.len(), nueva.plataformas.len(), t0.elapsed().as_millis(), self.inicio.elapsed().as_millis()
            ));
        }
        if let Ok(mut g) = self.lib.write() { *g = nueva; }
    }

    /// Copias de los favoritos y las estadísticas, para trabajar sin tener el candado tomado.
    fn propios(&self) -> (Map<String, Value>, Map<String, Value>) { (bloqueo(&self.favoritos).clone(), bloqueo(&self.stats).clone()) }

    fn cache_de_plataformas(&self) -> MutexGuard<'_, Option<CachePlat>> {
        let mut c = bloqueo(&self.cache_plat);
        if c.is_none() { *c = Some(CachePlat::cargar(&self.rutas.cache_plataformas(), &self.lb())); }
        c
    }

    /// `warmUp`: indexa en segundo plano los medios de cada plataforma para que abrirlas sea instantáneo.
    pub fn calentar(self: &Arc<Self>) {
        let lib = self.biblioteca();
        if lib.vacia { return; }
        let e = self.clone();
        let l = lib.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            e.refrescar_cache_de_plataformas(&l);
        });
        let e = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            let t0 = Instant::now();
            for p in &lib.plataformas {
                if !lib.indexada(&p.nombre) { lib.indice_medios(&p.nombre); }
                std::thread::sleep(Duration::from_millis(25));
            }
            e.log(&format!("Medios indexados ({:.1} s, en segundo plano)", t0.elapsed().as_secs_f64()));
        });
    }

    /// `refreshPlatCache`: recalcula el resumen de imágenes de las plataformas y lo guarda si cambió.
    fn refrescar_cache_de_plataformas(&self, lib: &Biblioteca) {
        if lib.plataformas.is_empty() { return; }
        let lb = Path::new(&lib.lb);
        let mut nuevo = CachePlat { lb: lib.lb.clone(), plats: Map::new(), cats: Map::new(), sucia: false };
        for p in &lib.plataformas { nuevo.plats.insert(p.nombre.clone(), medios::medios_plataforma(lb, &p.nombre)); }
        for c in lib.plataformas.iter().map(|p| p.categoria.clone()).collect::<std::collections::BTreeSet<_>>() {
            nuevo.cats.insert(c.clone(), medios::video_categoria(lb, &c).map(Value::String).unwrap_or(Value::Null));
        }
        let mut actual = self.cache_de_plataformas();
        let (cambio, sucia) = match actual.as_ref() { Some(a) => (a.plats != nuevo.plats || a.cats != nuevo.cats, a.sucia), None => (true, false) };
        if cambio || sucia {
            let _ = datos::escribir_json(&self.rutas.cache_plataformas(), &nuevo.a_json(), 1);
            if cambio { self.log("Imágenes de plataformas actualizadas (se verán al volver a abrir)"); }
        }
        *actual = Some(nuevo);
    }
}

/// Arranca el servidor en un puerto libre y devuelve el puerto.
pub fn arrancar(estado: Comun) -> std::io::Result<u16> {
    let xi = crate::ventanas::nombre_xinput();
    estado.log(&format!("Funciones de Windows listas (XInput: {})", if xi.is_empty() { "no encontrado" } else { xi }));
    estado.cargar_biblioteca();
    let oyente = std::net::TcpListener::bind("127.0.0.1:0")?;
    oyente.set_nonblocking(true)?;
    let puerto = oyente.local_addr()?.port();
    let app = rutas(estado.clone());
    let e = estado.clone();
    tauri::async_runtime::spawn(async move {
        match tokio::net::TcpListener::from_std(oyente) {
            Ok(l) => { if let Err(err) = axum::serve(l, app).await { e.log(&format!("Servidor: {err}")); } }
            Err(err) => e.log(&format!("Servidor: {err}")),
        }
    });
    estado.calentar();
    Ok(puerto)
}

fn rutas(estado: Comun) -> Router {
    Router::new()
        .route("/api/settings", get(ajustes_leer).post(ajustes_guardar))
        .route("/api/log", axum::routing::post(registro))
        .route("/api/setup", get(api_get).post(elegir_launchbox))
        .route("/api/favorite", axum::routing::post(favorito))
        .route("/api/launch", axum::routing::post(lanzar))
        .route("/api/close", axum::routing::post(cerrar))
        .route("/api/devlogo", axum::routing::post(logo_de_desarrolladora))
        .route("/api/reset", axum::routing::post(borrar_datos))
        .route("/api/{*resto}", get(api_get).post(no_existe))
        .fallback(archivos_get)
        .with_state(estado)
        .layer(middleware::from_fn(guardia))
}

/// Solo la interfaz de Pandora puede pedir cambios: los POST llevan `X-Pandora: 1` y, si traen Origin, es local.
async fn guardia(req: Request, next: Next) -> Response {
    if req.method() == Method::POST {
        let h = req.headers();
        let marca = h.get("x-pandora").and_then(|v| v.to_str().ok()) == Some("1");
        let origen = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(origen_local).unwrap_or(true);
        if !marca || !origen { return StatusCode::FORBIDDEN.into_response(); }
    }
    next.run(req).await
}

fn origen_local(o: &str) -> bool {
    let Some(resto) = o.strip_prefix("http://") else { return false };
    let (host, puerto) = match resto.split_once(':') { Some((h, p)) => (h, Some(p)), None => (resto, None) };
    (host == "localhost" || host == "127.0.0.1")
        && puerto.map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())).unwrap_or(true)
}

fn respuesta_json(v: &Value, con_charset: bool, sin_cache: bool) -> Response {
    let mut r = Response::new(axum::body::Body::from(serde_json::to_vec(v).unwrap_or_default()));
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(if con_charset { "application/json; charset=utf-8" } else { "application/json" }));
    if sin_cache { r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache")); }
    r
}

/// Node aceptaba cualquier cuerpo con JSON (la interfaz lo manda como texto): aquí igual.
fn cuerpo(texto: &str) -> Result<Value, Response> {
    let t = if texto.trim().is_empty() { "{}" } else { texto };
    serde_json::from_str(t).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
}

/// `!!valor` de JavaScript.
fn verdadero(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

fn clave_de(v: Option<&Value>) -> String {
    match v { Some(Value::String(s)) => s.clone(), Some(Value::Null) | None => "undefined".into(), Some(o) => o.to_string() }
}

async fn bloquear<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> { tokio::task::spawn_blocking(f).await.ok() }

async fn no_existe() -> StatusCode { StatusCode::NOT_FOUND }

// ---------- Ajustes, registro y bienvenida ----------

async fn ajustes_leer(State(e): State<Comun>) -> Response {
    respuesta_json(&datos::leer_json(&e.rutas.ajustes()).unwrap_or_else(|| json!({})), false, true)
}

async fn ajustes_guardar(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    match datos::escribir_json(&e.rutas.ajustes(), &v, 2) {
        Ok(()) => respuesta_json(&json!({ "ok": true }), false, false),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn registro(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let msg = match v.get("msg") { Some(Value::String(s)) => s.clone(), Some(Value::Null) | None => String::new(), Some(o) => o.to_string() };
    // Node cortaba a 200 unidades UTF-16 (`slice(0, 200)`).
    let u: Vec<u16> = msg.encode_utf16().take(200).collect();
    e.log(&format!("Interfaz: {}", String::from_utf16_lossy(&u)));
    respuesta_json(&json!({ "ok": true }), false, false)
}

async fn elegir_launchbox(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let dir = v.get("path").map(|p| match p { Value::String(s) => s.clone(), otro => otro.to_string() }).unwrap_or_default();
    let dir = dir.trim();
    let dir = dir.strip_prefix('"').unwrap_or(dir);
    let dir = dir.strip_suffix('"').unwrap_or(dir).to_string();
    if !datos::es_launchbox(&dir) {
        let error = format!("En «{dir}» no encuentro LaunchBox: debe tener la carpeta Data con Platforms.xml dentro.");
        return respuesta_json(&json!({ "ok": false, "error": error }), false, false);
    }
    let lb = std::path::absolute(&dir).map(|p| p.to_string_lossy().into_owned()).unwrap_or(dir);
    datos::guardar_launchbox(&e.rutas, &lb);
    if let Ok(mut g) = e.lb.write() { *g = lb.clone(); }
    // El resumen de imágenes de la carpeta anterior ya no vale.
    *bloqueo(&e.cache_plat) = None;
    let e2 = e.clone();
    let total = bloquear(move || { e2.cargar_biblioteca(); e2.calentar(); e2.biblioteca().juegos.len() }).await.unwrap_or(0);
    e.log(&format!("LaunchBox elegido: {lb}"));
    respuesta_json(&json!({ "ok": true, "path": lb, "total": total }), false, false)
}

// ---------- Datos propios ----------

async fn favorito(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let valor = verdadero(v.get("value"));
    {
        let mut f = bloqueo(&e.favoritos);
        f.insert(clave_de(v.get("id")), Value::Bool(valor));
        let _ = datos::escribir_json(&e.rutas.favoritos(), &Value::Object(f.clone()), 1);
    }
    e.recs_ver.fetch_add(1, Ordering::Relaxed);
    respuesta_json(&json!({ "ok": true, "favorite": valor }), true, false)
}

/// Borrar datos propios de Pandora (nunca toca LaunchBox).
async fn borrar_datos(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let rm = |p: &Path| std::fs::remove_dir_all(p).or_else(|_| std::fs::remove_file(p)).is_ok();
    let mut hecho: Vec<String> = Vec::new();
    for w in v.get("what").and_then(Value::as_array).cloned().unwrap_or_default() {
        let Some(w) = w.as_str() else { continue };
        match w {
            "favoritos" => { bloqueo(&e.favoritos).clear(); rm(&e.rutas.favoritos()); hecho.push(w.into()); }
            "estadisticas" => { bloqueo(&e.stats).clear(); rm(&e.rutas.estadisticas()); hecho.push(w.into()); }
            "ajustes" => { rm(&e.rutas.ajustes()); hecho.push(w.into()); }
            "registro" => { rm(&e.rutas.registro()); hecho.push(w.into()); }
            "logos" => { rm(&e.rutas.datos.join("logos")); e.logos.olvidar(); hecho.push(w.into()); }
            "carpeta" => { rm(&e.rutas.config_usuario()); hecho.push(w.into()); }
            "navegador" => { rm(&e.rutas.datos.join("navegador").join("Cache")); hecho.push(w.into()); }
            _ => {}
        }
    }
    e.recs_ver.fetch_add(1, Ordering::Relaxed);
    e.log(&format!("Datos borrados: {}", hecho.join(", ")));
    respuesta_json(&json!({ "ok": true, "done": hecho }), false, false)
}

// ---------- Juegos ----------

async fn lanzar(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let id = clave_de(v.get("id"));
    let app = v.get("app").and_then(Value::as_str).filter(|a| !a.is_empty()).map(String::from);
    let out = bloquear(move || {
        let out = lanzador::lanzar(&e, &id, app.as_deref());
        if let Some(err) = out.get("error").and_then(Value::as_str) { println!("No se pudo lanzar: {err}"); }
        out
    }).await.unwrap_or(Value::Null);
    respuesta_json(&out, true, false)
}

async fn cerrar(State(e): State<Comun>, texto: String) -> Response {
    if let Err(r) = cuerpo(&texto) { return r; }
    let out = bloquear(move || lanzador::cerrar(&e, "botón")).await.unwrap_or(Value::Null);
    respuesta_json(&out, true, false)
}

/// Quitar o buscar logos de desarrolladoras: llega en la etapa 6.
async fn logo_de_desarrolladora(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let nombre = v.get("name").and_then(Value::as_str).unwrap_or("");
    let lib = e.biblioteca();
    if nombre.is_empty() || !lib.todas_desarrolladoras.iter().any(|d| d.etiqueta == nombre) { return StatusCode::BAD_REQUEST.into_response(); }
    respuesta_json(&json!({ "ok": false, "error": "La búsqueda de logos llega en la etapa 6 de la mudanza a Rust." }), false, false)
}

// ---------- API de lectura ----------

fn consulta(q: Option<&str>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let dec = |s: &str| percent_decode_str(&s.replace('+', " ")).decode_utf8_lossy().into_owned();
    for par in q.unwrap_or("").split('&').filter(|p| !p.is_empty()) {
        let (k, v) = par.split_once('=').unwrap_or((par, ""));
        m.entry(dec(k)).or_insert_with(|| dec(v));
    }
    m
}

async fn api_get(State(e): State<Comun>, uri: Uri) -> Response {
    let Some(ruta) = archivos::decodificar_estricto(uri.path()) else { return StatusCode::BAD_REQUEST.into_response() };
    let q = consulta(uri.query());
    match bloquear(move || api(&e, &ruta, &q)).await {
        Some(Some(v)) => respuesta_json(&v, true, true),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn api(e: &Comun, ruta: &str, q: &HashMap<String, String>) -> Option<Value> {
    let lib = e.biblioteca();
    let lb = e.lb();
    let (fav, st) = e.propios();
    let p = Propios { favoritos: &fav, stats: &st };
    let arg = |k: &str| q.get(k).map(String::as_str);
    Some(match ruta {
        "/api/library" => {
            let mut c = e.cache_de_plataformas();
            lib.api_biblioteca(&p, c.as_mut()?, &e.logos)
        }
        "/api/recent" => json!({ "count": lib.ids_recientes(&st).len() }),
        "/api/recomendados" => json!({ "filas": [] }), // etapa 6
        "/api/games" => lib.api_juegos(arg("mode"), arg("platform"), &p),
        "/api/random" => lib.api_azar(arg("n"), arg("category"), &p),
        "/api/status" => e.lanzador.estado(),
        "/api/music" => musica(&lib, arg("platform"), arg("category")),
        "/api/soundpacks" => medios::paquetes_de_sonido(Path::new(&lb)),
        "/api/marcas" => json!({ "temas": marcas(&e.rutas) }),
        "/api/reload" => {
            e.cargar_biblioteca();
            *bloqueo(&e.cache_plat) = Some(CachePlat { lb: lb.clone(), plats: Map::new(), cats: Map::new(), sucia: true });
            json!({ "ok": true, "total": e.biblioteca().juegos.len() })
        }
        "/api/devlogos" => {
            // El reintento (`retry`) y la cola de búsqueda llegan en la etapa 6.
            if let Some(n) = arg("name").filter(|n| !n.is_empty()) {
                json!({ "logo": e.logos.url(n), "origen": e.logos.origen(n) })
            } else {
                let logos: Map<String, Value> = lib.todas_desarrolladoras.iter()
                    .map(|d| (d.etiqueta.clone(), e.logos.url(&d.etiqueta).map(Value::String).unwrap_or(Value::Null))).collect();
                json!({ "pending": 0, "logos": logos })
            }
        }
        "/api/setup" => json!({ "ok": datos::es_launchbox(&lb), "path": lb, "candidates": datos::buscar_launchbox(), "dataDir": e.rutas.datos.to_string_lossy() }),
        _ => return None,
    })
}

/// Una pista de música al azar: primero la música de fondo que haya en `Music/Background`; si no, una de los
/// juegos de esa plataforma o categoría.
fn musica(lib: &Biblioteca, plataforma: Option<&str>, categoria: Option<&str>) -> Value {
    let lb = Path::new(&lib.lb);
    let elegir = |l: &[String]| if l.is_empty() { Value::Null } else { json!(medios::url_medio(&l[fastrand::usize(..l.len())])) };
    let pistas = |nombre: &str| lib.indice_medios(nombre).todas_las_pistas();
    if let Some(c) = categoria.filter(|c| !c.is_empty()) {
        let fondo = medios::musica_de_fondo(lb, &format!("Platform Categories/{c}"));
        if !fondo.is_empty() { return json!({ "url": elegir(&fondo) }); }
        let mut ps: Vec<&crate::biblioteca::Plataforma> = lib.plataformas.iter().filter(|p| p.categoria == c).collect();
        for i in (1..ps.len()).rev() { ps.swap(i, fastrand::usize(..=i)); }
        for p in ps {
            let t = pistas(&p.nombre);
            if !t.is_empty() { return json!({ "url": elegir(&t) }); }
        }
        return json!({ "url": null });
    }
    let Some(plat) = plataforma.filter(|p| !p.is_empty()) else { return json!({ "url": null }) };
    let fondo = medios::musica_de_fondo(lb, &format!("Platforms/{plat}"));
    json!({ "url": elegir(&if fondo.is_empty() { pistas(plat) } else { fondo }) })
}

const MARCA_SONIDOS: [&str; 7] = ["startup", "move", "select", "back", "open", "error", "launch"];

/// Versión privada: logos y sonidos originales por tema en `datos/marcas/<tema>/` (nunca van a GitHub).
fn marcas(rutas: &Rutas) -> Value {
    let mut out = Map::new();
    let Ok(dirs) = std::fs::read_dir(rutas.marcas()) else { return Value::Object(out) };
    for d in dirs.flatten() {
        if !d.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
        let id = d.file_name().to_string_lossy().into_owned();
        let Ok(archivos) = std::fs::read_dir(d.path()) else { continue };
        let mut logo: Option<String> = None;
        let mut sonidos = Map::new();
        for f in archivos.flatten() {
            let nombre = f.file_name().to_string_lossy().into_owned();
            let (raiz, ext) = match nombre.rsplit_once('.') { Some((r, x)) => (r.to_lowercase(), x.to_lowercase()), None => (nombre.to_lowercase(), String::new()) };
            let url = format!("/mk/{}/{}", medios::codificar(&id), medios::codificar(&nombre));
            if raiz == "logo" && ["png", "svg", "webp", "jpg", "jpeg"].contains(&ext.as_str()) {
                logo = Some(url);
            } else if MARCA_SONIDOS.contains(&raiz.as_str()) && ["ogg", "mp3", "wav"].contains(&ext.as_str()) {
                sonidos.insert(raiz, Value::String(url));
            }
        }
        if logo.is_some() || !sonidos.is_empty() {
            let mut t = Map::new();
            t.insert("sounds".into(), Value::Object(sonidos));
            if let Some(l) = logo { t.insert("logo".into(), Value::String(l)); }
            out.insert(id, Value::Object(t));
        }
    }
    Value::Object(out)
}

// ---------- Archivos ----------

/// `/m/` medios de LaunchBox, `/dl/` logos, `/mk/` marcas y, para todo lo demás, la interfaz (`public/`).
async fn archivos_get(State(e): State<Comun>, metodo: Method, uri: Uri, cabeceras: HeaderMap) -> Response {
    let Some(ruta) = archivos::decodificar_estricto(uri.path()) else { return StatusCode::BAD_REQUEST.into_response() };
    if metodo != Method::GET && metodo != Method::HEAD { return StatusCode::NOT_FOUND.into_response(); }
    if let Some(rel) = ruta.strip_prefix("/m/") {
        let lb = e.lb();
        if lb.is_empty() { return StatusCode::NOT_FOUND.into_response(); }
        return archivos::servir(&metodo, &cabeceras, Path::new(&lb), rel, true).await;
    }
    if let Some(rel) = ruta.strip_prefix("/dl/") { return archivos::servir(&metodo, &cabeceras, &e.logos.dir, rel, true).await; }
    if let Some(rel) = ruta.strip_prefix("/mk/") { return archivos::servir(&metodo, &cabeceras, &e.rutas.marcas(), rel, true).await; }
    let rel = if ruta == "/" { "index.html" } else { ruta.as_str() };
    archivos::servir(&metodo, &cabeceras, &e.rutas.publico(), rel, false).await
}
