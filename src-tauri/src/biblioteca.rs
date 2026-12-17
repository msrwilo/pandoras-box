// La biblioteca de LaunchBox: lee los XML (solo lectura), arma plataformas, modos, géneros, desarrolladoras y
// series, y prepara las respuestas de /api/library, /api/games y /api/random. Traducción de `loadLibrary`,
// `publicGame`, `api` y `seriesLists` de server.js.
use crate::logos::Logos;
use crate::medios::{self, Indice};
use crate::meta::{self, AppExtra, Juego};
use crate::{orden, xml};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

pub struct AppAdicional {
    pub id: String,
    pub juego_id: String,
    pub nombre: String,
    pub ruta_app: String,
    pub linea: String,
    pub usa_emulador: bool,
    pub emulador_id: String,
    pub region: String,
    pub prioridad: f64,
}

pub struct Plataforma {
    pub nombre: String,
    pub categoria: String,
    pub desarrolladora: String,
    pub fabricante: String,
    pub cpu: String,
    pub memoria: String,
    pub graficos: String,
    pub sonido: String,
    pub pantalla: String,
    pub medio: String,
    pub max_controles: String,
    pub notas: String,
    pub anio: Option<i64>,
    pub generacion: Option<i64>,
    pub ids: Vec<String>,
}

impl Plataforma {
    /// Lo que va en /api/library: sin la lista de ids y con los medios de la plataforma en lugar del texto «Media».
    fn a_json(&self, medios: Value) -> Value {
        let mut o = Map::new();
        o.insert("name".into(), json!(self.nombre));
        o.insert("category".into(), json!(self.categoria));
        o.insert("count".into(), json!(self.ids.len()));
        o.insert("developer".into(), json!(self.desarrolladora));
        o.insert("manufacturer".into(), json!(self.fabricante));
        o.insert("cpu".into(), json!(self.cpu));
        o.insert("memory".into(), json!(self.memoria));
        o.insert("graphics".into(), json!(self.graficos));
        o.insert("sound".into(), json!(self.sonido));
        o.insert("display".into(), json!(self.pantalla));
        o.insert("media".into(), medios);
        o.insert("maxControllers".into(), json!(self.max_controles));
        o.insert("notes".into(), json!(self.notas));
        o.insert("year".into(), self.anio.map(|a| json!(a)).unwrap_or(Value::Null));
        o.insert("generation".into(), self.generacion.map(|a| json!(a)).unwrap_or(Value::Null));
        Value::Object(o)
    }
}

/// Un grupo de juegos con nombre (modo de juego, género, desarrolladora o serie).
pub struct Coleccion {
    pub id: String,
    pub etiqueta: String,
    pub desc: String,
    pub ids: Vec<String>,
}

type Indices = Mutex<HashMap<String, Arc<OnceLock<Arc<Indice>>>>>;

pub struct Biblioteca {
    /// Carpeta de LaunchBox con la que se leyó.
    pub lb: String,
    pub juegos: Vec<Juego>,
    pub indice: HashMap<String, usize>,
    pub apps: HashMap<String, AppAdicional>,
    pub plataformas: Vec<Plataforma>,
    pub modos: Vec<Arc<Coleccion>>,
    pub generos: Vec<Arc<Coleccion>>,
    pub desarrolladoras: Vec<Arc<Coleccion>>,
    pub todas_desarrolladoras: Vec<Arc<Coleccion>>,
    pub series: Vec<Arc<Coleccion>>,
    pub colecciones: HashMap<String, Arc<Coleccion>>,
    pub vacia: bool,
    pub cargada_en: u128,
    indices: Indices,
    medios_juego: Mutex<HashMap<String, Arc<Map<String, Value>>>>,
    logos_serie: Mutex<HashMap<String, Option<String>>>,
}

/// Datos propios de Pandora que se mezclan con lo de LaunchBox al mostrar un juego.
pub struct Propios<'a> {
    pub favoritos: &'a Map<String, Value>,
    pub stats: &'a Map<String, Value>,
}

/// Nombre «limpio» de una desarrolladora: sin país, sin «Inc.», «Ltd.», «Co.»…
fn nombre_desarrolladora(d: &str) -> String {
    let mut s = d.split(';').next().unwrap_or("").to_string();
    // /\s*\((?:Japan|US|USA|Europe|UK)\)\s*$/i
    let t = s.trim_end();
    let min = t.to_lowercase();
    for p in ["(japan)", "(usa)", "(us)", "(europe)", "(uk)"] {
        if min.ends_with(p) {
            let corte = t.len() - p.len();
            s = t[..corte].trim_end().to_string();
            break;
        }
    }
    // /,?\s+(?:Inc|Ltd|Co|Corp|LLC)\.?$/i
    let t = s.strip_suffix('.').unwrap_or(&s);
    let min = t.to_lowercase();
    for p in ["inc", "ltd", "corp", "llc", "co"] {
        if min.ends_with(p) {
            let resto = &t[..t.len() - p.len()];
            if resto.ends_with(char::is_whitespace) {
                let r = resto.trim_end();
                s = r.strip_suffix(',').unwrap_or(r).to_string();
                break;
            }
        }
    }
    s.trim().to_string()
}

fn como_numero_js(s: Option<&str>) -> f64 {
    let t = s.unwrap_or("").trim();
    if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
}

/// Agrupa ids por clave, en el orden en que aparece cada clave por primera vez.
fn agrupar(ids: impl Iterator<Item = (String, Vec<String>)>) -> Vec<(String, Vec<String>)> {
    let mut pos: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (id, claves) in ids {
        for k in claves {
            let i = *pos.entry(k.clone()).or_insert_with(|| { out.push((k, Vec::new())); out.len() - 1 });
            out[i].1.push(id.clone());
        }
    }
    out
}

impl Biblioteca {
    pub fn vacia(lb: &str) -> Biblioteca {
        Biblioteca {
            lb: lb.to_string(), juegos: vec![], indice: HashMap::new(), apps: HashMap::new(), plataformas: vec![],
            modos: vec![], generos: vec![], desarrolladoras: vec![], todas_desarrolladoras: vec![], series: vec![],
            colecciones: HashMap::new(), vacia: true, cargada_en: ahora_ms(),
            indices: Mutex::new(HashMap::new()), medios_juego: Mutex::new(HashMap::new()), logos_serie: Mutex::new(HashMap::new()),
        }
    }

    /// `loadLibrary`: lee Platforms.xml, Parents.xml y Data/Platforms/*.xml de LaunchBox.
    pub fn cargar(lb: &str) -> Biblioteca {
        if !crate::datos::es_launchbox(lb) { return Biblioteca::vacia(lb); }
        let datos = Path::new(lb).join("Data");
        let plataformas_xml = xml::registros(&xml::leer(&datos.join("Platforms.xml")), "Platform");
        let padres = xml::registros(&xml::leer(&datos.join("Parents.xml")), "Parent");
        let mut padre_de: HashMap<String, String> = HashMap::new();
        for p in &padres {
            if let (Some(n), Some(c)) = (p.get("PlatformName"), p.get("ParentPlatformCategoryName")) {
                if !n.is_empty() && !c.is_empty() { padre_de.insert(n.clone(), c.clone()); }
            }
        }

        let mut juegos: Vec<Juego> = Vec::new();
        let mut indice: HashMap<String, usize> = HashMap::new();
        let mut por_plataforma: HashMap<String, Vec<String>> = HashMap::new();
        let mut versiones: HashMap<String, usize> = HashMap::new();
        let mut apps: Vec<AppAdicional> = Vec::new();
        let mut apps_pos: HashMap<String, usize> = HashMap::new();

        let mut archivos: Vec<String> = Vec::new();
        if let Ok(it) = std::fs::read_dir(datos.join("Platforms")) {
            for e in it.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.to_lowercase().ends_with(".xml") { archivos.push(n); }
            }
        }
        for f in archivos {
            let texto = xml::leer(&datos.join("Platforms").join(&f));
            for a in xml::registros(&texto, "AdditionalApplication") {
                let get = |k: &str| a.get(k).cloned().unwrap_or_default();
                let juego_id = get("GameID");
                if !juego_id.is_empty() {
                    *versiones.entry(juego_id.clone()).or_insert(0) += 1;
                }
                if !juego_id.is_empty() && !get("Id").is_empty() && !get("ApplicationPath").is_empty() {
                    let nuevo = AppAdicional {
                        id: get("Id"), juego_id,
                        nombre: nombre_app(&a),
                        ruta_app: get("ApplicationPath"), linea: get("CommandLine"),
                        usa_emulador: get("UseEmulator") == "true", emulador_id: get("EmulatorId"), region: get("Region"),
                        prioridad: { let p = como_numero_js(a.get("Priority").map(String::as_str)); if p.is_finite() { p } else { 0.0 } },
                    };
                    match apps_pos.get(&nuevo.id) { Some(&i) => apps[i] = nuevo, None => { apps_pos.insert(nuevo.id.clone(), apps.len()); apps.push(nuevo); } }
                }
            }
            for g in xml::registros(&texto, "Game") {
                if g.get("Hide").map(String::as_str) == Some("true") { continue; }
                let Some(juego) = Juego::normalizar(&g) else { continue };
                if let Some(p) = &juego.plataforma { por_plataforma.entry(p.clone()).or_default().push(juego.id.clone()); }
                match indice.get(&juego.id) { Some(&i) => juegos[i] = juego, None => { indice.insert(juego.id.clone(), juegos.len()); juegos.push(juego); } }
            }
        }
        for (id, n) in &versiones { if let Some(&i) = indice.get(id) { juegos[i].versiones = *n; } }
        for a in &apps {
            if let Some(&i) = indice.get(&a.juego_id) { juegos[i].apps.push(AppExtra { id: a.id.clone(), nombre: a.nombre.clone() }); }
        }

        // Orden de los títulos: una vez para todos (con el mismo orden que `localeCompare(…, 'es')`) y luego
        // cada lista se ordena por ese rango, con desempate por la posición que ya tenía.
        let rango = rangos(&juegos);
        let ordenar = |ids: &mut Vec<String>| ids.sort_by_key(|id| rango[indice[id]]);

        let mut plataformas: Vec<Plataforma> = Vec::new();
        for p in &plataformas_xml {
            let Some(nombre) = p.get("Name") else { continue };
            let Some(ids) = por_plataforma.get(nombre) else { continue };
            if ids.is_empty() { continue; }
            let mut ids = ids.clone();
            ordenar(&mut ids);
            let get = |k: &str| p.get(k).cloned().unwrap_or_default();
            let cat_padre = padre_de.get(nombre).cloned().filter(|s| !s.is_empty());
            let cat_para_info = cat_padre.clone().or_else(|| p.get("Category").cloned().filter(|s| !s.is_empty())).unwrap_or_default();
            let (anio, generacion) = meta::info_plataforma(nombre, p.get("ReleaseDate").map(String::as_str).unwrap_or(""), &cat_para_info);
            plataformas.push(Plataforma {
                nombre: nombre.clone(),
                categoria: if cat_para_info.is_empty() { "Otros".into() } else { cat_para_info },
                desarrolladora: get("Developer"), fabricante: get("Manufacturer"), cpu: get("Cpu"), memoria: get("Memory"),
                graficos: get("Graphics"), sonido: get("Sound"), pantalla: get("Display"), medio: get("Media"),
                max_controles: get("MaxControllers"), notas: get("Notes"), anio, generacion, ids,
            });
        }
        plataformas.sort_by(|a, b| {
            a.anio.filter(|x| *x != 0).unwrap_or(9999).cmp(&b.anio.filter(|x| *x != 0).unwrap_or(9999))
                .then_with(|| orden::comparar(&a.nombre, &b.nombre))
        });

        let en_orden = |f: &dyn Fn(&Juego) -> Vec<String>| -> Vec<(String, Vec<String>)> {
            let mut g = agrupar(plataformas.iter().flat_map(|p| p.ids.iter()).map(|id| (id.clone(), f(&juegos[indice[id]]))));
            for (_, ids) in g.iter_mut() { ordenar(ids); }
            g
        };

        let modos: Vec<Arc<Coleccion>> = meta::MODOS_DE_JUEGO.iter().filter_map(|m| {
            let mut ids: Vec<String> = plataformas.iter().flat_map(|p| p.ids.iter()).filter(|id| (m.prueba)(&juegos[indice[*id]])).cloned().collect();
            ordenar(&mut ids);
            if ids.is_empty() { None } else { Some(Arc::new(Coleccion { id: m.id.into(), etiqueta: m.etiqueta.into(), desc: m.desc.into(), ids })) }
        }).collect();

        let mut generos: Vec<Arc<Coleccion>> = en_orden(&|g| g.generos.clone()).into_iter()
            .map(|(l, ids)| Arc::new(Coleccion { id: format!("g:{l}"), desc: format!("Juegos de {}.", l.to_lowercase()), etiqueta: l, ids })).collect();
        generos.sort_by(|a, b| b.ids.len().cmp(&a.ids.len()));

        let mut todas_desarrolladoras: Vec<Arc<Coleccion>> = en_orden(&|g| if g.desarrolladora.is_empty() { vec![] } else { vec![nombre_desarrolladora(&g.desarrolladora)] })
            .into_iter().map(|(l, ids)| Arc::new(Coleccion { id: format!("d:{l}"), desc: format!("Juegos desarrollados por {l}."), etiqueta: l, ids })).collect();
        todas_desarrolladoras.sort_by(|a, b| orden::comparar_base(&a.etiqueta, &b.etiqueta));
        let mut desarrolladoras: Vec<Arc<Coleccion>> = todas_desarrolladoras.iter().filter(|d| d.ids.len() >= 10).cloned().collect();
        desarrolladoras.sort_by(|a, b| b.ids.len().cmp(&a.ids.len()));

        let mut series: Vec<Arc<Coleccion>> = en_orden(&|g| g.series.clone()).into_iter().filter(|(_, ids)| ids.len() >= 2)
            .map(|(l, ids)| Arc::new(Coleccion { id: format!("s:{l}"), desc: format!("Los {} juegos de la serie {l} que tienes, de todas las consolas.", ids.len()), etiqueta: l, ids })).collect();
        series.sort_by(|a, b| orden::comparar_base(&a.etiqueta, &b.etiqueta));

        let mut colecciones: HashMap<String, Arc<Coleccion>> = HashMap::new();
        for c in modos.iter().chain(&generos).chain(&todas_desarrolladoras).chain(&series) { colecciones.insert(c.id.clone(), c.clone()); }

        Biblioteca {
            lb: lb.to_string(), juegos, indice, apps: apps.into_iter().map(|a| (a.id.clone(), a)).collect(), plataformas,
            modos, generos, desarrolladoras, todas_desarrolladoras, series, colecciones, vacia: false, cargada_en: ahora_ms(),
            indices: Mutex::new(HashMap::new()), medios_juego: Mutex::new(HashMap::new()), logos_serie: Mutex::new(HashMap::new()),
        }
    }

    pub fn juego(&self, id: &str) -> Option<&Juego> { self.indice.get(id).map(|&i| &self.juegos[i]) }

    // ---------- Medios ----------

    /// El índice de medios de una plataforma (se arma la primera vez que se pide).
    pub fn indice_medios(&self, plataforma: &str) -> Arc<Indice> {
        let celda = self.indices.lock().unwrap_or_else(|e| e.into_inner()).entry(plataforma.to_string()).or_default().clone();
        celda.get_or_init(|| Arc::new(medios::indexar(Path::new(&self.lb), plataforma))).clone()
    }

    pub fn indexada(&self, plataforma: &str) -> bool {
        self.indices.lock().unwrap_or_else(|e| e.into_inner()).get(plataforma).map(|c| c.get().is_some()).unwrap_or(false)
    }

    pub fn medios_del_juego(&self, g: &Juego) -> Arc<Map<String, Value>> {
        if let Some(m) = self.medios_juego.lock().unwrap_or_else(|e| e.into_inner()).get(&g.id) { return m.clone(); }
        let idx = self.indice_medios(g.plataforma.as_deref().unwrap_or(""));
        let m = Arc::new(medios::medios_de(&self.lb, &idx, g));
        self.medios_juego.lock().unwrap_or_else(|e| e.into_inner()).insert(g.id.clone(), m.clone());
        m
    }

    // ---------- Juegos hacia la interfaz ----------

    /// `publicGame`: el juego con sus datos propios (favorito, partidas) y, si se pide, sus medios.
    pub fn juego_publico(&self, g: &Juego, p: &Propios, con_medios: bool) -> Value {
        let favorito = p.favoritos.get(&g.id).cloned().unwrap_or(json!(g.favorito));
        let (mut veces, mut tiempo, mut ultima) = (g.veces, g.tiempo, g.ultima.clone());
        if let Some(s) = p.stats.get(&g.id) {
            veces += s.get("plays").and_then(Value::as_f64).unwrap_or(0.0);
            tiempo += s.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
            let last = s.get("last").and_then(Value::as_str).unwrap_or("");
            if ultima.is_empty() || last > ultima.as_str() { ultima = last.to_string(); }
        }
        let mut o = g.a_json(favorito, veces, tiempo, &ultima);
        if con_medios { o.insert("media".into(), Value::Object((*self.medios_del_juego(g)).clone())); }
        Value::Object(o)
    }

    /// `recentIds`: los últimos juegos jugados, del más nuevo al más viejo (máximo 20).
    pub fn ids_recientes(&self, stats: &Map<String, Value>) -> Vec<String> {
        let mut v: Vec<(usize, &String, &str)> = stats.iter().enumerate().filter_map(|(i, (id, s))| {
            let t = ["lastAt", "last"].iter().find_map(|k| s.get(*k).and_then(Value::as_str).filter(|x| !x.is_empty()))?;
            if self.indice.contains_key(id) { Some((i, id, t)) } else { None }
        }).collect();
        v.sort_by(|a, b| b.2.cmp(a.2).then(b.0.cmp(&a.0)));
        v.into_iter().take(20).map(|(_, id, _)| id.clone()).collect()
    }

    fn juegos_de(&self, ids: &[String], p: &Propios) -> Vec<Value> {
        ids.iter().filter_map(|id| self.juego(id)).map(|g| self.juego_publico(g, p, true)).collect()
    }

    // ---------- Respuestas de la API ----------

    /// `/api/games`
    pub fn api_juegos(&self, modo: Option<&str>, plataforma: Option<&str>, p: &Propios) -> Value {
        match modo {
            Some("recent") => json!({ "mode": "recent", "games": self.juegos_de(&self.ids_recientes(p.stats), p) }),
            Some("all") => json!({ "mode": "all", "games": self.juegos.iter().map(|g| self.juego_publico(g, p, true)).collect::<Vec<_>>() }),
            Some(m) if !m.is_empty() => match self.colecciones.get(m) {
                Some(c) => json!({ "mode": c.id, "games": self.juegos_de(&c.ids, p) }),
                None => json!({ "games": [] }),
            },
            _ => match plataforma.and_then(|n| self.plataformas.iter().find(|x| x.nombre == n)) {
                Some(pl) => json!({ "platform": pl.nombre, "games": self.juegos_de(&pl.ids, p) }),
                None => json!({ "games": [] }),
            },
        }
    }

    /// `/api/random`: juegos al azar que tengan video, para el modo espectador.
    pub fn api_azar(&self, n: Option<&str>, categoria: Option<&str>, p: &Propios) -> Value {
        let pedido = como_numero_js(n);
        let n = (if pedido.is_nan() || pedido == 0.0 { 30.0 } else { pedido }).min(100.0);
        let mut pool: Vec<&String> = self.plataformas.iter()
            .filter(|x| categoria.map(|c| c.is_empty() || x.categoria == c).unwrap_or(true))
            .flat_map(|x| x.ids.iter()).collect();
        let mut out: Vec<Value> = Vec::new();
        while (out.len() as f64) < n && !pool.is_empty() {
            let i = fastrand::usize(..pool.len());
            let id = pool.swap_remove(i);
            let Some(g) = self.juego(id) else { continue };
            let v = self.juego_publico(g, p, true);
            if v.get("media").and_then(|m| m.get("video")).is_some() { out.push(v); }
        }
        json!({ "games": out })
    }

    /// El logo de una serie: el del juego más antiguo que tenga uno (`seriesLogo`).
    fn logo_de_serie(&self, s: &Coleccion) -> Option<String> {
        if let Some(l) = self.logos_serie.lock().unwrap_or_else(|e| e.into_inner()).get(&s.id) { return l.clone(); }
        let mut por_edad: Vec<&Juego> = s.ids.iter().filter_map(|id| self.juego(id)).collect();
        por_edad.sort_by_key(|g| g.anio.filter(|x| *x != 0).unwrap_or(9999));
        let logo = por_edad.iter().take(12).find_map(|g| {
            self.medios_del_juego(g).get("logo").and_then(|l| l.get(0)).and_then(Value::as_str).map(String::from)
        });
        self.logos_serie.lock().unwrap_or_else(|e| e.into_inner()).insert(s.id.clone(), logo.clone());
        logo
    }

    /// `/api/library`. `plat_cache` da los medios de plataformas y categorías (guardados en datos/).
    pub fn api_biblioteca(&self, p: &Propios, cache: &mut CachePlat, logos: &Logos, recs: Value) -> Value {
        let lb = Path::new(&self.lb);
        let mut cats: Vec<(String, Vec<Value>, usize)> = Vec::new();
        for pl in &self.plataformas {
            let m = cache.plataforma(&pl.nombre, lb);
            let j = pl.a_json(m);
            match cats.iter_mut().find(|(c, _, _)| *c == pl.categoria) {
                Some((_, l, n)) => { l.push(j); *n += pl.ids.len(); }
                None => cats.push((pl.categoria.clone(), vec![j], pl.ids.len())),
            }
        }
        let orden_cat = ["Consoles", "Handhelds", "Arcade", "Computers"];
        cats.sort_by_key(|(c, _, _)| orden_cat.iter().position(|x| x == c).map(|i| i + 1).unwrap_or(99));
        let categorias: Vec<Value> = cats.into_iter().map(|(nombre, plats, juegos)| {
            let video = cache.categoria(&nombre, lb);
            json!({ "name": nombre, "label": meta::etiqueta_categoria(&nombre), "platforms": plats, "games": juegos, "video": video })
        }).collect();

        let pub_ = |l: &[Arc<Coleccion>], con_logo: bool| -> Vec<Value> {
            l.iter().map(|c| {
                let mut o = json!({ "id": c.id, "label": c.etiqueta, "desc": c.desc, "count": c.ids.len() });
                if con_logo { o["logo"] = logos.url(&c.etiqueta).map(Value::String).unwrap_or(Value::Null); }
                o
            }).collect()
        };
        let (inicio, todas) = self.listas_de_series(p);
        json!({
            "categories": categorias,
            "total": self.juegos.len(),
            "modes": pub_(&self.modos, false),
            "genres": pub_(&self.generos, false),
            "developers": pub_(&self.desarrolladoras, true),
            "developersAll": pub_(&self.todas_desarrolladoras, true),
            "series": inicio,
            "seriesAll": todas,
            "recent": { "count": self.ids_recientes(p.stats).len() },
            "recs": recs,
            "empty": self.vacia,
            "path": self.lb,
        })
    }

    /// `seriesLists`: en el inicio salen primero las series favoritas y luego las grandes (8 juegos o más).
    fn listas_de_series(&self, p: &Propios) -> (Vec<Value>, Vec<Value>) {
        struct S { v: Value, favorita: bool, cuenta: usize, etiqueta: String }
        let todas: Vec<S> = self.series.iter().map(|s| {
            let favorita = p.favoritos.get(&s.id) == Some(&Value::Bool(true));
            let v = json!({ "id": s.id, "label": s.etiqueta, "desc": s.desc, "count": s.ids.len(), "logo": self.logo_de_serie(s), "favorite": favorita });
            S { v, favorita, cuenta: s.ids.len(), etiqueta: s.etiqueta.clone() }
        }).collect();
        let mut inicio: Vec<&S> = todas.iter().filter(|s| s.favorita || s.cuenta >= 8).collect();
        inicio.sort_by(|a, b| b.favorita.cmp(&a.favorita).then(b.cuenta.cmp(&a.cuenta)).then_with(|| orden::comparar(&a.etiqueta, &b.etiqueta)));
        let inicio_v = inicio.iter().map(|s| s.v.clone()).collect();
        let mut resto: Vec<&S> = todas.iter().collect();
        resto.sort_by(|a, b| b.favorita.cmp(&a.favorita));
        (inicio_v, resto.iter().map(|s| s.v.clone()).collect())
    }
}

fn ahora_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Rango de cada juego por su título de orden (`sortTitle`), según `localeCompare(…, 'es')`; empatan los iguales.
fn rangos(juegos: &[Juego]) -> Vec<u32> {
    let mut idx: Vec<usize> = (0..juegos.len()).collect();
    idx.sort_by(|&a, &b| orden::comparar(&juegos[a].titulo_orden, &juegos[b].titulo_orden));
    let mut r = vec![0u32; juegos.len()];
    let mut actual = 0u32;
    for (n, &i) in idx.iter().enumerate() {
        if n > 0 && orden::comparar(&juegos[idx[n - 1]].titulo_orden, &juegos[i].titulo_orden) != std::cmp::Ordering::Equal { actual += 1; }
        r[i] = actual;
    }
    r
}

/// `Name || Version || 'Otra versión'` sin el «Jugar la Versión» del principio ni los «...» del final.
fn nombre_app(a: &xml::Registro) -> String {
    let por_defecto = "Otra versión";
    let crudo = ["Name", "Version"].iter().find_map(|k| a.get(*k).filter(|s| !s.is_empty())).cloned().unwrap_or_else(|| por_defecto.to_string());
    let prefijo = "jugar la versión";
    let n = prefijo.chars().count();
    let mut s = crudo.as_str();
    let primeros: String = s.chars().take(n).collect();
    if primeros.to_lowercase() == prefijo { s = s[primeros.len()..].trim_start(); }
    let s = s.strip_suffix("...").unwrap_or(s).trim();
    if s.is_empty() { por_defecto.to_string() } else { s.to_string() }
}

// ---------- Resumen de imágenes de plataformas, guardado en datos/ ----------

/// Resumen de las imágenes y videos de las plataformas guardado en `datos/cache-plataformas.json`: al abrir se
/// usa al instante y se revisa en segundo plano (con el disco frío, recorrer las carpetas tardaba segundos).
pub struct CachePlat {
    pub lb: String,
    pub plats: Map<String, Value>,
    pub cats: Map<String, Value>,
    pub sucia: bool,
}

impl CachePlat {
    pub fn cargar(archivo: &Path, lb: &str) -> CachePlat {
        let vacio = CachePlat { lb: lb.to_string(), plats: Map::new(), cats: Map::new(), sucia: false };
        let Some(Value::Object(c)) = crate::datos::leer_json(archivo) else { return vacio };
        if c.get("lb").and_then(Value::as_str) != Some(lb) { return vacio; }
        let mapa = |k: &str| match c.get(k) { Some(Value::Object(m)) => m.clone(), _ => Map::new() };
        CachePlat { lb: lb.to_string(), plats: mapa("plats"), cats: mapa("cats"), sucia: false }
    }

    pub fn plataforma(&mut self, nombre: &str, lb: &Path) -> Value {
        if !self.plats.contains_key(nombre) { self.plats.insert(nombre.into(), medios::medios_plataforma(lb, nombre)); self.sucia = true; }
        self.plats[nombre].clone()
    }

    pub fn categoria(&mut self, nombre: &str, lb: &Path) -> Value {
        if !self.cats.contains_key(nombre) {
            self.cats.insert(nombre.into(), medios::video_categoria(lb, nombre).map(Value::String).unwrap_or(Value::Null));
            self.sucia = true;
        }
        self.cats[nombre].clone()
    }

    pub fn a_json(&self) -> Value { json!({ "lb": self.lb, "plats": self.plats, "cats": self.cats }) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn desarrolladoras() {
        assert_eq!(nombre_desarrolladora("Capcom Co., Ltd."), "Capcom Co.");
        assert_eq!(nombre_desarrolladora("Capcom (Japan)"), "Capcom");
        assert_eq!(nombre_desarrolladora("Capcom  (USA)  "), "Capcom");
        assert_eq!(nombre_desarrolladora("Konami; Otro"), "Konami");
        assert_eq!(nombre_desarrolladora("Acme Inc"), "Acme");
        assert_eq!(nombre_desarrolladora("Acme, Inc."), "Acme");
        assert_eq!(nombre_desarrolladora("Inc"), "Inc");
        assert_eq!(nombre_desarrolladora("Rocinc"), "Rocinc");
        assert_eq!(nombre_desarrolladora("Atari Corp"), "Atari");
    }

    #[test]
    fn nombres_de_apps() {
        let r = |n: &str| -> xml::Registro { [("Name".to_string(), n.to_string())].into_iter().collect() };
        assert_eq!(nombre_app(&r("Jugar la Versión Japonesa...")), "Japonesa");
        assert_eq!(nombre_app(&r("Versión pirata")), "Versión pirata");
        assert_eq!(nombre_app(&Default::default()), "Otra versión");
    }
}
