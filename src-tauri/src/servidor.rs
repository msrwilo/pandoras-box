// Servidor local (127.0.0.1, puerto libre). Mismas rutas y respuestas que server.js, para que
// la interfaz (public/) no note el cambio. Etapa 3: ajustes, registro, bienvenida, marcas y archivos.
// La biblioteca, los medios y los juegos llegan en las etapas 4 a 6 (por ahora responden vacío).
use crate::datos::{self, Rutas};
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Map, Value};
use std::sync::{Arc, RwLock};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

pub struct Estado {
    pub rutas: Rutas,
    pub lb: RwLock<String>,
}
pub type Comun = Arc<Estado>;

impl Estado {
    pub fn nuevo(rutas: Rutas) -> Comun {
        let mut lb = datos::launchbox_configurado(&rutas);
        // Sin LaunchBox válido, la interfaz muestra la bienvenida con los que encontró.
        if !datos::es_launchbox(&lb) {
            lb.clear();
            let hallados = datos::buscar_launchbox();
            if !hallados.is_empty() {
                datos::registrar(&rutas, &format!("LaunchBox encontrado (falta confirmarlo): {}", hallados.join(", ")));
            }
        }
        Arc::new(Estado { rutas, lb: RwLock::new(lb) })
    }
    fn lb(&self) -> String { self.lb.read().map(|s| s.clone()).unwrap_or_default() }
    fn log(&self, msg: &str) { datos::registrar(&self.rutas, msg) }
}

/// Arranca el servidor en un puerto libre y devuelve el puerto.
pub fn arrancar(estado: Comun) -> std::io::Result<u16> {
    let oyente = std::net::TcpListener::bind("127.0.0.1:0")?;
    oyente.set_nonblocking(true)?;
    let puerto = oyente.local_addr()?.port();
    let app = rutas(estado.clone());
    tauri::async_runtime::spawn(async move {
        match tokio::net::TcpListener::from_std(oyente) {
            Ok(l) => {
                if let Err(e) = axum::serve(l, app).await { estado.log(&format!("Servidor: {e}")); }
            }
            Err(e) => estado.log(&format!("Servidor: {e}")),
        }
    });
    Ok(puerto)
}

fn sin_cache() -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))
}

fn rutas(estado: Comun) -> Router {
    let api = Router::new()
        .route("/api/settings", get(ajustes_leer).post(ajustes_guardar))
        .route("/api/log", axum::routing::post(registro))
        .route("/api/setup", get(bienvenida).post(elegir_launchbox))
        .route("/api/library", get(biblioteca))
        .route("/api/marcas", get(|State(e): State<Comun>| async move { Json(json!({ "temas": marcas(&e.rutas) })) }))
        .route("/api/soundpacks", get(|| async { Json(json!({ "packs": [] })) }))
        .route("/api/status", get(|| async { Json(json!({ "running": null, "last": null, "exitBinding": null })) }))
        .route("/api/recent", get(|| async { Json(json!({ "count": 0 })) }))
        .route("/api/recomendados", get(|| async { Json(json!({ "filas": [] })) }))
        .route("/api/{*resto}", get(no_existe).post(no_existe))
        .layer(sin_cache())
        .with_state(estado.clone());

    let marcas = Router::new()
        .nest_service("/mk", ServeDir::new(estado.rutas.marcas()))
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400")));

    let publico = Router::new()
        .fallback_service(ServeDir::new(estado.rutas.publico()))
        .layer(sin_cache());

    api.merge(marcas)
        .merge(publico)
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

/// Node aceptaba cualquier cuerpo con JSON (la interfaz lo manda como texto): aquí igual.
fn cuerpo(texto: &str) -> Result<Value, Response> {
    let t = if texto.trim().is_empty() { "{}" } else { texto };
    serde_json::from_str(t).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
}

async fn no_existe() -> StatusCode { StatusCode::NOT_FOUND }

async fn ajustes_leer(State(e): State<Comun>) -> Json<Value> {
    Json(datos::leer_json(&e.rutas.ajustes()).unwrap_or_else(|| json!({})))
}

async fn ajustes_guardar(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    match datos::escribir_json(&e.rutas.ajustes(), &v, 2) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn registro(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let msg = match v.get("msg") { Some(Value::String(s)) => s.clone(), Some(Value::Null) | None => String::new(), Some(o) => o.to_string() };
    // Node cortaba a 200 unidades UTF-16 (`slice(0, 200)`).
    let u: Vec<u16> = msg.encode_utf16().take(200).collect();
    let corto = String::from_utf16_lossy(&u);
    e.log(&format!("Interfaz: {corto}"));
    Json(json!({ "ok": true })).into_response()
}

async fn bienvenida(State(e): State<Comun>) -> Json<Value> {
    let lb = e.lb();
    Json(json!({
        "ok": datos::es_launchbox(&lb),
        "path": lb,
        "candidates": datos::buscar_launchbox(),
        "dataDir": e.rutas.datos.to_string_lossy(),
    }))
}

async fn elegir_launchbox(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let dir = v.get("path").and_then(Value::as_str).unwrap_or("").trim();
    let dir = dir.strip_prefix('"').unwrap_or(dir);
    let dir = dir.strip_suffix('"').unwrap_or(dir);
    if !datos::es_launchbox(dir) {
        let error = format!("En «{dir}» no encuentro LaunchBox: debe tener la carpeta Data con Platforms.xml dentro.");
        return Json(json!({ "ok": false, "error": error })).into_response();
    }
    let lb = std::path::absolute(dir).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| dir.to_string());
    datos::guardar_launchbox(&e.rutas, &lb);
    if let Ok(mut g) = e.lb.write() { *g = lb.clone(); }
    e.log(&format!("LaunchBox elegido: {lb}"));
    // La lectura de la biblioteca llega en la etapa 4.
    Json(json!({ "ok": true, "path": lb, "total": 0 })).into_response()
}

/// Etapa 3: biblioteca vacía con la forma que espera la interfaz. La lectura real llega en la etapa 4.
async fn biblioteca(State(e): State<Comun>) -> Json<Value> {
    let lb = e.lb();
    Json(json!({
        "categories": [], "total": 0, "modes": [], "genres": [], "developers": [], "developersAll": [],
        "series": [], "seriesAll": [], "recent": { "count": 0 }, "recs": [],
        "empty": !datos::es_launchbox(&lb), "path": lb,
    }))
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
            let url = format!("/mk/{}/{}", codificar(&id), codificar(&nombre));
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

/// Igual que `encodeURIComponent` de JavaScript.
pub fn codificar(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}
