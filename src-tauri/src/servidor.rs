// Servidor local (127.0.0.1, puerto libre). Mismas rutas y respuestas que server.js, para que la interfaz
// (public/) no note el cambio. Etapa 4: biblioteca, juegos, medios, datos propios y archivos.
// Etapa 5: el lanzador de juegos (lanzador.rs). Etapa 6: recomendados (recomendar.rs) y búsqueda de logos (logos.rs).
use crate::biblioteca::{Biblioteca, CachePlat, Propios};
use crate::datos::{self, Rutas};
use crate::logos::Logos;
use crate::lanzador::{self, Lanzador};
use crate::recomendar::{self, Fila, JuegoR, Motor, PlatR};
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
    /// Filas de recomendados ya calculadas, con la biblioteca y la versión para las que se calcularon.
    recs: Mutex<Option<((u128, u64), Arc<Vec<Fila>>)>>,
    recs_log: Mutex<Option<String>>,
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
        let para_log = rutas.clone();
        Arc::new(Estado {
            favoritos: Mutex::new(leer_mapa(&rutas.favoritos())),
            stats: Mutex::new(leer_mapa(&rutas.estadisticas())),
            logos: Logos::nuevo(&rutas.datos, move |m| datos::registrar(&para_log, m)),
            lib: RwLock::new(Arc::new(Biblioteca::vacia(&lb))),
            cache_plat: Mutex::new(None),
            lanzador: Lanzador::default(),
            recs_ver: AtomicU64::new(0),
            recs: Mutex::new(None),
            recs_log: Mutex::new(None),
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

    /// `recs`: las filas de recomendados. Se calculan al pedirlas y se guardan hasta que cambie la biblioteca, una
    /// partida o un favorito. Las correcciones de 2D/3D salen de datos/dimensiones.json si existe (aquí solo se lee).
    pub fn recomendados(&self) -> Arc<Vec<Fila>> {
        let lib = self.biblioteca();
        if lib.juegos.is_empty() { return Arc::new(Vec::new()); }
        let clave = (lib.cargada_en, self.recs_ver.load(Ordering::Relaxed));
        if let Some((k, f)) = bloqueo(&self.recs).as_ref() { if *k == clave { return f.clone(); } }
        let (fav, st) = self.propios();
        let juegos: Vec<JuegoR> = lib.juegos.iter().map(|g| JuegoR {
            id: g.id.clone(), title: g.titulo.clone(), platform: g.plataforma.clone(), year: g.anio, genres: g.generos.clone(),
            developer: g.desarrolladora.clone(), series_list: g.series.clone(), modes: g.modos.clone(),
            max_players: g.max_jugadores, simultaneous: g.simultaneo, alternating: g.alternado,
            community: g.comunidad, votes: g.votos, stars: g.estrellas, play_count: g.veces, play_time: g.tiempo,
            last_played: g.ultima.clone(), lb_favorite: g.favorito, instalado: !g.ruta_app.is_empty() || !g.apps.is_empty(),
        }).collect();
        let plats: Vec<PlatR> = lib.plataformas.iter().map(|p| PlatR { name: p.nombre.clone(), category: p.categoria.clone(), generation: p.generacion, year: p.anio }).collect();
        let excepciones = match datos::leer_json(&self.rutas.datos.join("dimensiones.json")) { Some(Value::Object(m)) => m, _ => Map::new() };
        // Solo para pruebas (pruebas/recs.js): PANDORA_AHORA=<milisegundos> fija «la hora de hoy» para comparar con Node.
        let ahora = std::env::var("PANDORA_AHORA").ok().and_then(|v| v.parse::<f64>().ok());
        let filas = Motor::crear(&juegos, &plats, &st, &fav, &excepciones, ahora).todas(recomendar::por_fila());
        let total: usize = filas.iter().map(|f| f.juegos.len()).sum();
        let marca = format!("{}:{}", lib.juegos.len(), filas.len());
        let mut ultimo = bloqueo(&self.recs_log);
        if ultimo.as_deref() != Some(marca.as_str()) {
            *ultimo = Some(marca);
            self.log(&format!("Recomendados: {} filas con {} juegos (biblioteca de {})", filas.len(), total, lib.juegos.len()));
        }
        let filas = Arc::new(filas);
        *bloqueo(&self.recs) = Some((clave, filas.clone()));
        filas
    }

    /// Lo que el inicio necesita: qué filas hay y cuántos juegos trae cada una (sin los juegos).
    fn resumen_de_recomendados(&self) -> Value {
        Value::Array(self.recomendados().iter().map(|f| json!({ "id": f.id, "titulo": f.titulo, "count": f.juegos.len() })).collect())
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
            e.buscar_logos(false);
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

    /// `fetchDevLogos`: busca en segundo plano los logos de las desarrolladoras con 5 juegos o más (se apaga en Ajustes).
    fn buscar_logos(&self, forzar: bool) {
        if !forzar && leer_mapa(&self.rutas.ajustes()).get("devLogos") == Some(&Value::Bool(false)) { return; }
        let lib = self.biblioteca();
        let mut lista: Vec<&Arc<crate::biblioteca::Coleccion>> = lib.todas_desarrolladoras.iter().filter(|d| d.ids.len() >= 5).collect();
        lista.sort_by(|a, b| b.ids.len().cmp(&a.ids.len()));
        if !lista.is_empty() { self.logos.quiero(lista.into_iter().map(|d| d.etiqueta.clone()).collect()); }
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

/// Revisar logos de desarrolladoras: quitar uno equivocado o buscarlo otra vez (nunca se borra: va a logos/papelera).
async fn logo_de_desarrolladora(State(e): State<Comun>, texto: String) -> Response {
    let v = match cuerpo(&texto) { Ok(v) => v, Err(r) => return r };
    let nombre = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    if nombre.is_empty() || !e.biblioteca().todas_desarrolladoras.iter().any(|d| d.etiqueta == nombre) { return (StatusCode::BAD_REQUEST, "{}").into_response(); }
    let accion = v.get("action").and_then(Value::as_str).unwrap_or("").to_string();
    let out = bloquear(move || {
        match accion.as_str() { "quitar" => e.logos.quitar(&nombre), "buscar" => e.logos.investigar(&nombre), _ => {} }
        json!({ "ok": true, "logo": e.logos.url(&nombre), "pending": e.logos.pendientes() })
    }).await.unwrap_or(Value::Null);
    respuesta_json(&out, false, false)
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
            let resumen = e.resumen_de_recomendados();
            lib.api_biblioteca(&p, c.as_mut()?, &e.logos, resumen)
        }
        "/api/recent" => json!({ "count": lib.ids_recientes(&st).len() }),
        "/api/recomendados" if arg("resumen").is_some_and(|v| !v.is_empty()) => json!({ "filas": e.resumen_de_recomendados() }),
        "/api/recomendados" => {
            // Las filas con sus juegos ya armados (con medios) y la frase de por qué se recomiendan.
            let filas: Vec<Value> = e.recomendados().iter().filter_map(|f| {
                let juegos: Vec<Value> = f.juegos.iter().filter_map(|x| {
                    let g = lib.juego(&x.id)?;
                    let mut v = lib.juego_publico(g, &p, true);
                    if let Value::Object(o) = &mut v { o.insert("razon".into(), json!(x.razon)); }
                    Some(v)
                }).collect();
                if juegos.is_empty() { None } else { Some(json!({ "id": f.id, "titulo": f.titulo, "semilla": f.semilla, "juegos": juegos })) }
            }).collect();
            json!({ "filas": filas })
        }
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
            if arg("retry").is_some_and(|v| !v.is_empty()) { e.logos.reintentar(); e.buscar_logos(true); }
            if let Some(n) = arg("name").filter(|n| !n.is_empty()) {
                json!({ "logo": e.logos.url(n), "origen": e.logos.origen(n) })
            } else {
                let logos: Map<String, Value> = lib.todas_desarrolladoras.iter()
                    .map(|d| (d.etiqueta.clone(), e.logos.url(&d.etiqueta).map(Value::String).unwrap_or(Value::Null))).collect();
                json!({ "pending": e.logos.pendientes(), "logos": logos })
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

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::{Read, Write};

    /// Pide algo al servidor con un TCP a mano: (código, cuerpo).
    fn pedir(puerto: u16, metodo: &str, ruta: &str, cuerpo: &str, marca: bool) -> (u16, String) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", puerto)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let extra = if marca { "X-Pandora: 1\r\n" } else { "" };
        write!(s, "{metodo} {ruta} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{extra}Content-Length: {}\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
        let mut crudo = Vec::new();
        let _ = s.read_to_end(&mut crudo);
        let t = String::from_utf8_lossy(&crudo).into_owned();
        let (cab, cuerpo) = t.split_once("\r\n\r\n").unwrap_or((&t, ""));
        let codigo = cab.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let cuerpo = if cab.to_lowercase().contains("transfer-encoding: chunked") {
            // cuerpo en trozos: tamaño en hexadecimal, CRLF, datos, CRLF…
            let (mut out, mut resto) = (String::new(), cuerpo);
            while let Some((n, r)) = resto.split_once("\r\n") {
                let n = usize::from_str_radix(n.trim(), 16).unwrap_or(0);
                if n == 0 || r.len() < n { break; }
                out.push_str(&r[..n]);
                resto = r[n..].trim_start_matches("\r\n");
            }
            out
        } else { cuerpo.to_string() };
        (codigo, cuerpo)
    }
    fn json_de(puerto: u16, ruta: &str) -> Value { serde_json::from_str(&pedir(puerto, "GET", ruta, "", false).1).unwrap_or(Value::Null) }
    fn ids(v: &Value) -> Vec<String> { v.as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap().to_string()).collect() }

    #[test]
    fn servidor_biblioteca_marcas_y_peticiones_protegidas() {
        let tmp = std::env::temp_dir().join(format!("pandora-srv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (app, lb, datos) = (tmp.join("app"), tmp.join("LaunchBox"), tmp.join("datos"));
        std::fs::create_dir_all(lb.join("Data").join("Platforms")).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(lb.join("Data").join("Platforms.xml"), "<?xml version=\"1.0\"?>\n<LaunchBox><Platform><Name>Sega Genesis</Name><Category>Consoles</Category></Platform></LaunchBox>").unwrap();
        let mut juegos = String::from("<?xml version=\"1.0\"?>\n<LaunchBox>\
            <Game><ID>a</ID><Title>Uno</Title><Platform>Sega Genesis</Platform><Developer>Sega</Developer><PlayMode>Un Jugador</PlayMode><MaxPlayers>1</MaxPlayers><Genre>Platform</Genre></Game>\
            <Game><ID>b</ID><Title>Dos</Title><Platform>Sega Genesis</Platform><Developer>Capcom</Developer><PlayMode>Un Jugador; Multijugador</PlayMode><MaxPlayers>2</MaxPlayers><Genre>Fighting</Genre></Game>");
        for i in 0..24 {
            let n = format!("{:02}", i + 1);
            juegos += &format!("<Game><ID>g{n}</ID><Title>Juego {n}</Title><Platform>Sega Genesis</Platform><Developer>Sega</Developer><PlayMode>Un Jugador</PlayMode><MaxPlayers>1</MaxPlayers><Genre>Platform</Genre><ApplicationPath>Games\\{n}.zip</ApplicationPath><CommunityStarRating>{:.1}</CommunityStarRating><CommunityStarRatingTotalVotes>{}</CommunityStarRatingTotalVotes></Game>", 3.0 + i as f64 / 10.0, 20 + i);
        }
        juegos += "</LaunchBox>";
        std::fs::write(lb.join("Data").join("Platforms").join("Sega Genesis.xml"), juegos).unwrap();
        // Estadísticas de Recientes: mismas reglas que la prueba de Node.
        let mut st = Map::new();
        let p = |plays: u32, last: &str| json!({ "plays": plays, "seconds": 60, "last": last });
        st.insert("g21".into(), p(1, "2026-01-01"));
        st.insert("g22".into(), p(1, "2026-01-01"));
        st.insert("fantasma".into(), p(1, "2026-11-30"));
        st.insert("g23".into(), json!({ "plays": 0, "seconds": 0, "last": "" }));
        for i in 1..=20 { st.insert(format!("g{i:02}"), p(1, &format!("2026-02-{i:02}"))); }
        st.insert("g01".into(), p(1, "2026-02-05"));
        st.insert("a".into(), json!({ "plays": 2, "seconds": 100, "last": "2026-02-20", "lastAt": "2026-02-20T10:00:00.000Z" }));
        st.insert("b".into(), json!({ "plays": 1, "seconds": 100, "last": "2026-02-20", "lastAt": "2026-02-20T18:30:00.000Z" }));
        std::fs::create_dir_all(datos.join("marcas").join("anillo")).unwrap();
        std::fs::write(datos.join("estadisticas.json"), serde_json::to_string(&Value::Object(st)).unwrap()).unwrap();
        std::fs::write(datos.join("marcas").join("anillo").join("logo.png"), "x").unwrap();
        std::fs::write(datos.join("marcas").join("anillo").join("move.wav"), "x").unwrap();
        std::fs::write(datos.join("config.json"), json!({ "launchboxPath": lb.to_string_lossy() }).to_string()).unwrap();
        std::fs::write(datos.join("ajustes.json"), r#"{"devLogos":false}"#).unwrap(); // sin buscar logos en internet
        std::env::remove_var("LB_PATH");

        let estado = Estado::nuevo(Rutas { app, datos: datos.clone() });
        let puerto = arrancar(estado).unwrap();

        let lib = json_de(puerto, "/api/library");
        assert_eq!(lib["total"], 26);
        let etiquetas: Vec<&str> = lib["developersAll"].as_array().unwrap().iter().map(|d| d["label"].as_str().unwrap()).collect();
        assert_eq!(etiquetas, vec!["Capcom", "Sega"]);
        // Recientes: máximo 20, del más nuevo al más viejo; sin juegos fuera de la biblioteca ni partidas sin fecha.
        assert_eq!(lib["recent"], json!({ "count": 20 }));
        assert_eq!(json_de(puerto, "/api/recent"), json!({ "count": 20 }));
        let rec = json_de(puerto, "/api/games?mode=recent");
        let r = ids(&rec["games"]);
        assert_eq!(r.len(), 20);
        assert_eq!(&r[..4], ["b", "a", "g20", "g19"]);
        assert_eq!(&r[17..], ["g05", "g01", "g04"]);
        assert!(!r.iter().any(|i| ["g02", "g03", "fantasma", "g21", "g22", "g23"].contains(&i.as_str())));
        // Recomendados: filas con juegos de la biblioteca, cada uno con su razón y sus medios; el resumen coincide.
        let recs = json_de(puerto, "/api/recomendados");
        let filas = recs["filas"].as_array().unwrap();
        assert!(filas.len() >= 2 && filas.iter().any(|f| f["id"] == "parati"));
        let mut vistos = std::collections::HashSet::new();
        for f in filas {
            let js = f["juegos"].as_array().unwrap();
            assert!(f["titulo"].as_str().is_some_and(|t| !t.is_empty()) && !js.is_empty() && js.len() <= 20, "{}", f["id"]);
            for g in js {
                assert!(g["razon"].is_string() && g["media"].is_object() && g["title"].is_string());
                assert!(g.get("appPath").is_none(), "no se filtran rutas");
                assert!(vistos.insert(g["id"].as_str().unwrap().to_string()), "un juego no se repite entre filas");
            }
        }
        let resumen = json_de(puerto, "/api/recomendados?resumen=1");
        let esperado: Vec<Value> = filas.iter().map(|f| json!({ "id": f["id"], "titulo": f["titulo"], "count": f["juegos"].as_array().unwrap().len() })).collect();
        assert_eq!(resumen["filas"], Value::Array(esperado));
        assert_eq!(lib["recs"], resumen["filas"]);
        // Un favorito cambia las filas (se vuelven a calcular) y se quita sin problema.
        assert_eq!(pedir(puerto, "POST", "/api/favorite", r#"{"id":"g01","value":true}"#, true).0, 200);
        assert!(json_de(puerto, "/api/recomendados?resumen=1")["filas"].as_array().unwrap().len() >= 2);
        assert_eq!(pedir(puerto, "POST", "/api/favorite", r#"{"id":"g01","value":false}"#, true).0, 200);
        let mk = json_de(puerto, "/api/marcas");
        assert!(mk["temas"]["anillo"]["logo"].is_string() && mk["temas"]["anillo"]["sounds"]["move"].is_string());
        // Peticiones protegidas
        assert_eq!(pedir(puerto, "POST", "/api/settings", "{}", false).0, 403);
        assert_eq!(pedir(puerto, "POST", "/api/settings", "{}", true).0, 200);
        assert_eq!(pedir(puerto, "GET", "/api/dry?id=a", "", false).0, 404);
        assert_eq!(pedir(puerto, "GET", "/%E0%A4%A", "", false).0, 400);
        // Logos: nombre desconocido → 400; con ajustes devLogos=false no hay búsqueda sola.
        assert_eq!(pedir(puerto, "POST", "/api/devlogo", r#"{"name":"Nadie","action":"buscar"}"#, true).0, 400);
        assert_eq!(json_de(puerto, "/api/devlogos")["pending"], 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
