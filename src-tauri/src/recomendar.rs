// Motor de recomendados. Hace lo que hacía lib/recomendar.js: recibe la biblioteca ya cargada, las estadísticas y los
// favoritos, y devuelve filas de juegos instalados que no se han jugado (o casi no). No lee disco.
//
// Puntaje base = parecido (género, serie, desarrolladora, plataforma, época) × calificación.
// Calificación = la de la comunidad de LaunchBox ponderada por número de votos (promedio bayesiano): un 5,0 con 2 votos
// pesa menos que un 4,5 con 500. Si se calificó el juego (estrellas), cuenta la mitad.
// En cada fila: máximo 2 juegos por serie y un solo juego por título (sin repetir el mismo juego en otra consola).
//
// Las cuentas siguen el mismo orden de operaciones que en JavaScript para que los puntajes salgan iguales.
use crate::orden;
use regex::Regex;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

// ---------- Ajustes del motor ----------
const POR_FILA: usize = 20;
const MAX_POR_SERIE: usize = 2;
const CASI_NO_SEGUNDOS: f64 = 20.0 * 60.0; // menos de 20 min y no más de 2 partidas = «casi no jugado»: se puede recomendar
const CASI_NO_PARTIDAS: f64 = 2.0;
const VOTOS_CONFIANZA: f64 = 15.0; // m del promedio bayesiano: con 15 votos, la calificación propia pesa la mitad
const SEMILLAS: usize = 25; // cuántos juegos del historial forman el perfil de «Para ti»
const VIDA_MEDIA_DIAS: f64 = 180.0; // el peso de un juego jugado se reduce a la mitad cada 180 días (mínimo 25 %)
const MIN_CORTAS: usize = 5; // «Partidas cortas» solo aparece si hay al menos esto
const OTRA_DIMENSION: f64 = 0.7; // «Porque jugaste»: factor si el juego es 2D y el jugado 3D (o al revés)
const SOLO_GENERO_PARECIDO: f64 = 0.4; // «Porque jugaste»: si solo se parecen en género pide este parecido…
const SOLO_GENERO_CALIF: f64 = 4.0; // …y esta calificación de la comunidad

// Peso de cada parte del parecido (suman 1).
const P_GENERO: f64 = 0.35;
const P_SERIE: f64 = 0.25;
const P_DESARROLLADORA: f64 = 0.15;
const P_PLATAFORMA: f64 = 0.10;
const P_EPOCA: f64 = 0.15;

/// Un juego con los campos que usa el motor (los que deja `meta.normalizeGame`).
#[derive(Clone, Debug, Default)]
pub struct JuegoR {
    pub id: String,
    pub title: String,
    pub platform: Option<String>,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    pub developer: String,
    pub series_list: Vec<String>,
    pub modes: Vec<String>,
    pub max_players: Option<f64>,
    pub simultaneous: bool,
    pub alternating: bool,
    pub community: Option<f64>,
    pub votes: f64,
    pub stars: Option<f64>,
    pub play_count: f64,
    pub play_time: f64,
    pub last_played: String,
    pub lb_favorite: bool,
    pub instalado: bool,
}

/// Una plataforma con lo que usa el motor.
#[derive(Clone, Debug, Default)]
pub struct PlatR {
    pub name: String,
    pub category: String,
    pub generation: Option<i64>,
    pub year: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dim { D2, D3 }
impl Dim { pub fn texto(self) -> &'static str { if self == Dim::D2 { "2d" } else { "3d" } } }

/// Un juego recomendado: su id y la frase de por qué.
#[derive(Clone, Debug)]
pub struct Elegido { pub id: String, pub puntaje: f64, pub razon: String }

/// Una fila de la pantalla de recomendados.
#[derive(Clone, Debug)]
pub struct Fila { pub id: String, pub titulo: String, pub semilla: Option<String>, pub juegos: Vec<Elegido> }

// ---------- Utilidades ----------
fn clamp(v: f64, a: f64, b: f64) -> f64 { v.max(a).min(b) }

/// Cómo imprime JavaScript un número (enteros sin decimales).
fn js_num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e21 { format!("{}", x as i128) } else { format!("{x}") }
}
fn fmt1(n: f64) -> String { js_num((n * 10.0 + 0.5).floor() / 10.0).replace('.', ",") }

fn re(patron: &str) -> Regex { Regex::new(patron).expect("patrón de recomendar.rs") }

/// Título comparable: sin acentos, sin lo que va entre paréntesis o corchetes (región, versión), sin signos.
pub fn norm_titulo(t: &str) -> String {
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let r = R.get_or_init(|| [re(r"(?i)^(.+?),\s*the(?-u:\b)"), re(r"\([^)]*\)|\[[^\]]*\]"), re(r"[^a-z0-9]+"), re(r"^the ")]);
    // «Legend of Zelda, The: Link's Awakening» = «The Legend of Zelda: Link's Awakening».
    let a = r[0].replace(t, "the $1").to_lowercase();
    let sin_marcas: String = unicode_normalization::UnicodeNormalization::nfd(a.as_str()).filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    let b = r[1].replace_all(&sin_marcas, " ").replace('&', " and ");
    let c = r[2].replace_all(&b, " ");
    r[3].replace(&c, "").trim().to_string()
}

/// Igual que `devName` de server.js: «Capcom Co., Ltd.» y «Capcom (Japan)» cuentan como la misma.
fn nombre_dev(d: &str) -> String {
    static R: OnceLock<[Regex; 2]> = OnceLock::new();
    let r = R.get_or_init(|| [re(r"(?i)\s*\((?:Japan|US|USA|Europe|UK)\)\s*$"), re(r"(?i),?\s+(?:Inc|Ltd|Co|Corp|LLC)\.?$")]);
    let primero = d.split(';').next().unwrap_or("");
    let a = r[0].replace(primero, "");
    let b = r[1].replace(&a, "");
    b.strip_suffix(',').unwrap_or(&b).trim().to_lowercase()
}

// ---------- 2D o 3D ----------
// LaunchBox no guarda este dato: se deduce de la plataforma y el género. Habrá errores; se corrigen con las
// excepciones de la persona (datos/dimensiones.json, mandan) o con la lista EXCEPCIONES de aquí (la que viene con Pandora).
const PLAT_2D: [&str; 23] = ["Atari 2600", "ColecoVision", "Mattel Intellivision", "Nintendo Entertainment System", "Sega Master System",
    "NEC TurboGrafx-16", "NEC TurboGrafx-CD", "PC Engine SuperGrafx", "Sega Genesis", "Sega CD", "Sega 32X", "Super Nintendo Entertainment System",
    "Nintendo Game Boy", "Sega Game Gear", "Nintendo Game Boy Color", "SNK Neo Geo Pocket Color", "WonderSwan Color", "Nintendo Game Boy Advance",
    "Microsoft MSX", "Sharp X68000", "ScummVM", "Arcade 80's", "Arcade 90's"];
const PLAT_3D: [&str; 15] = ["Nintendo 64", "Sony Playstation 2", "Nintendo GameCube", "Microsoft Xbox", "Microsoft Xbox 360", "Sony Playstation 3",
    "Nintendo Wii", "Nintendo 3DS", "Nintendo Wii U", "Sony Playstation 4", "Nintendo Switch", "Sony PSP", "Sega Naomi", "Teknoparrot", "Arcade Y2K"];
const GEN_2D: [&str; 7] = ["Puzle", "Pinball", "Novela visual", "Juego de mesa", "Casino", "Laberinto", "Preguntas"];
const GEN_3D: [&str; 3] = ["Carreras", "Simulador de vuelo", "Simulación de vehículos"];

// [título normalizado (expresión), '2d' | '3d', plataforma opcional (expresión)]. Se busca al principio del título
// y gana la primera que coincide. Criterio: 2D = se juega en un plano con gráficos dibujados (de lado, desde arriba
// o isométrico); los de lado con gráficos 3D (2,5D, como Guacamelee) cuentan como 2D.
const PORTATIL_2D: &str = "^(?:Nintendo Game Boy(?: Color)?|Sega Game Gear|Sega Genesis|Sega Master System)$";
const EXCEPCIONES: &[(&str, Dim, Option<&str>)] = &[
    // Versiones 2D de juegos 3D en consolas 2D (van primero para ganarles a las de abajo)
    ("virtua fighter|battle arena toshinden|toshinden|mortal kombat 4|tomb raider|ready 2 rumble|wetrix", Dim::D2, Some(PORTATIL_2D)),
    ("exit", Dim::D2, Some("Sony PSP")),
    // 3D en plataformas que casi siempre son 2D (Super FX, 32X, primeros 3D de PC)
    ("star fox|starwing|stunt race fx|vortex|dirt trax fx|virtua racing|virtua fighter|doom(?: ii| 64)?$|final doom|wolfenstein 3d|quake|duke nukem 3d|descent|heretic|hexen|tomb raider|magic carpet|wing commander|x wing|tie fighter|ultima underworld|system shock", Dim::D3, None),
    ("tekken|soul blade|soul edge|soulcalibur|soul calibur|battle arena toshinden|toshinden|street fighter ex|mortal kombat 4|bushido blade|dead or alive|bloody roar|virtua fighter|power stone|ready 2 rumble", Dim::D3, None),
    ("metal slug 3d", Dim::D3, None),
    // 3D en plataformas mixtas o que la regla de género manda a 2D
    ("panzer dragoon|nights into dreams", Dim::D3, Some("Sega Saturn")),
    ("clock tower ii|rat attack|sheep|shipwreckers|t ai fu", Dim::D3, Some("Sony Playstation$")),
    ("tetrisphere|wetrix|bombastic|flipnic", Dim::D3, None),
    ("portal|rime|brothers a tale|superliminal|unfinished swan|donut county|untitled goose game|monopoly", Dim::D3, Some("^Windows$")),
    // 2D en plataformas que casi siempre son 3D
    ("castlevania symphony of the night|mega man x4|mega man x5|mega man x6|mega man 8|rayman(?: origins| legends| advance)?$|oddworld abe s|abe s|metal slug|street fighter alpha|street fighter iii|street fighter 3|marvel vs capcom|marvel super heroes|x men vs street fighter|capcom vs snk|snk vs capcom|guilty gear|king of fighters|darkstalkers|vampire savior|samurai shodown|garou|blazblue|skullgirls|jojo s bizarre adventure$|new super mario bros|donkey kong country returns|donkey kong country tropical freeze|kirby s return to dream land|kirby triple deluxe|kirby planet robobot|wario land|shovel knight|celeste|hollow knight|cuphead|ori and the|braid|limbo|spelunky|dead cells|sonic mania|super meat boy|odin sphere|muramasa|dragon s crown|castlevania dawn of sorrow|castlevania portrait of ruin|castlevania order of ecclesia|pokemon (?:diamond|pearl|platinum|heartgold|soulsilver|black|white)|ikaruga|psyvariar|demon front|zupapa", Dim::D2, None),
    // 1.6.3: isométricos o de arriba, en cualquier plataforma
    ("hades$|hades ii$|cult of the lamb", Dim::D2, None),
    // Windows: la mayoría de los indies son 2D aunque sean recientes
    ("20 minutes till dawn|ape out|axiom verge|bastion|blasphemous|bloodstained|bloons td|botanicula|breath of the nes|castle of illusion|cave story|chrono trigger|deltarune|diablo ii|don t starve|environmental station alpha|fallout$|fallout 2 a post|fallout shelter|gato roboto|gorogoa|gris|guacamelee|hotline miami|hylics|hyper light drifter|i wanna be the guy|into the breach|jump king|machinarium|mad father|maldita castilla|milk inside a bag|mini metro|monkey island 2|secret of monkey island|moonlighter|nidhogg|night in the woods|papers please|planet of lana|plants vs zombies|pokemmo|pony island|reventure|samorost|speedrunners|stardew valley|superbrothers|binding of isaac|dark queen of mortholme|thomas was alone|to the moon|undertale|va 11 hall a|world of goo|inside|unravel|creaks|many pieces of mr coo|age of empires ii|dwarf fortress|scott pilgrim|genesis noir|virtuaverse|south park the (?:stick|fractured)|buddy simulator", Dim::D2, Some("^Windows$")),
];

fn excepciones_compiladas() -> &'static Vec<(Regex, Dim, Option<Regex>)> {
    static R: OnceLock<Vec<(Regex, Dim, Option<Regex>)>> = OnceLock::new();
    R.get_or_init(|| EXCEPCIONES.iter()
        .map(|(t, d, p)| (re(&format!("^(?:{t})(?: |$)")), *d, p.map(re))).collect())
}

fn en(lista: &[&str], x: &str) -> bool { lista.contains(&x) }
fn es_2d_plataforma(n: &str) -> bool { en(&PLAT_2D, n) }

/// `dimension`: `Some(D2)`, `Some(D3)` o `None` (no se sabe). `excepciones` son las de la persona: por id o por `t:título`.
pub fn dimension(g: &JuegoR, plat: Option<&PlatR>, excepciones: &Map<String, Value>) -> Option<Dim> {
    let t = norm_titulo(&g.title);
    let propia = [g.id.clone(), format!("t:{t}")].iter().find_map(|k| match excepciones.get(k) {
        Some(Value::String(s)) if s == "2d" => Some(Dim::D2),
        Some(Value::String(s)) if s == "3d" => Some(Dim::D3),
        _ => None,
    });
    if propia.is_some() { return propia; }
    let plataforma = g.platform.as_deref().unwrap_or("");
    for (rt, d, rp) in excepciones_compiladas() {
        if rt.is_match(&t) && rp.as_ref().is_none_or(|p| p.is_match(plataforma)) { return Some(*d); }
    }
    let nombre = plataforma;
    let generos = &g.genres;
    let tiene = |lista: &[&str]| generos.iter().any(|x| en(lista, x));
    let (tiene2, tiene3) = (tiene(&GEN_2D), tiene(&GEN_3D));
    let es = |x: &str| generos.iter().any(|y| y == x);
    // En consolas 3D, «Puzle» junto con Acción o Aventura no basta (Banjo, Katamari, ICO): 2D solo si todos sus géneros son de 2D.
    let solo2 = !generos.is_empty() && generos.iter().all(|x| en(&GEN_2D, x));
    if es_2d_plataforma(nombre) { return Some(Dim::D2); }
    if en(&PLAT_3D, nombre) { return Some(if solo2 { Dim::D2 } else { Dim::D3 }); }
    if nombre == "Sony Playstation" || nombre == "Sega Saturn" {
        if tiene3 || es("Deportes") { return Some(Dim::D3); }
        if tiene2 || es("Beat 'em up") { return Some(Dim::D2); }
        if es("Pelea") { return Some(if nombre == "Sega Saturn" { Dim::D2 } else { Dim::D3 }); }
        return Some(if nombre == "Sony Playstation" { Dim::D3 } else { Dim::D2 });
    }
    if nombre == "Sega Dreamcast" { return if es("Pelea") { None } else if solo2 { Some(Dim::D2) } else { Some(Dim::D3) }; }
    if nombre == "Nintendo DS" { return Some(if tiene3 { Dim::D3 } else { Dim::D2 }); }
    let vacia = PlatR::default();
    let p = plat.unwrap_or(&vacia);
    if nombre == "MS-DOS" || nombre == "Windows" {
        let y = g.year.filter(|y| *y != 0).or(p.year.filter(|y| *y != 0)).unwrap_or(0);
        if tiene3 && y >= 1990 { return Some(Dim::D3); }
        if es("Disparos") && y >= 1993 { return Some(Dim::D3); }
        if nombre == "Windows" && y >= 2000 && !tiene2 { return Some(Dim::D3); }
        return if y != 0 && y < 1996 { Some(Dim::D2) } else if nombre == "MS-DOS" { Some(Dim::D2) } else { None };
    }
    if nombre == "Daphne" || nombre == "Nintendo Virtual Boy" { return None; }
    // Plataformas que no están en las listas: por generación o por año.
    let gen = p.generation.filter(|x| *x != 0);
    let y = p.year.filter(|x| *x != 0).or(g.year.filter(|x| *x != 0));
    if let Some(gn) = gen {
        if gn <= 4 { return Some(Dim::D2); }
        if gn >= 6 { return Some(if solo2 { Dim::D2 } else { Dim::D3 }); }
    }
    if p.category == "Arcade" {
        if let Some(y) = y { return if y < 1995 { Some(Dim::D2) } else if y >= 2000 { Some(Dim::D3) } else { None }; }
    }
    if let Some(y) = y { if y < 1993 { return Some(Dim::D2); } }
    None
}

// ---------- Motor ----------

struct Rasgos {
    partidas: f64,
    segundos: f64,
    ultima: String,
    generos: Vec<String>,
    series: Vec<String>,
    dev: String,
    titulo: String,
    gen: Option<i64>,
    cat: String,
    anio: Option<i64>,
    favorito: bool,
    instalado: bool,
    multi: bool,
    coop: bool,
    calif: f64,
    q: f64,
    dim: Option<Dim>,
}

struct Partes { genero: f64, serie: f64, desarrolladora: f64, plataforma: f64, epoca: f64 }
struct Parecido { v: f64, partes: Partes }

struct Item { r: usize, puntaje: f64, razon: String }

pub struct Motor<'a> {
    lista: &'a [JuegoR],
    favoritos: &'a Map<String, Value>,
    r: Vec<Rasgos>,
    candidatos: Vec<usize>,
    historial: Vec<(usize, f64)>,
    semillas: Vec<(usize, f64)>,
    afinidad: HashMap<usize, f64>,
    razon_afin: HashMap<usize, String>,
    usados: HashSet<String>,
    usados_tit: HashSet<String>,
    compartir: bool,
}

fn unicos(v: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in v { if !out.contains(x) { out.push(x.clone()); } }
    out
}

/// `Date.parse` de las fechas que guarda Pandora y LaunchBox (solo fecha, o fecha y hora ISO). Milisegundos.
fn fecha_ms(t: &str) -> Option<f64> {
    if t.len() == 10 {
        let d = chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()?;
        return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis() as f64);
    }
    chrono::DateTime::parse_from_rfc3339(t).ok().map(|d| d.timestamp_millis() as f64)
}

fn titulo_dev(dev: &str) -> String { dev.split(';').next().unwrap_or("").trim().to_string() }

impl<'a> Motor<'a> {
    /// `crear`. `ahora` en milisegundos (si no, la hora de hoy); `excepciones` son las de dimensiones.json.
    pub fn crear(lista: &'a [JuegoR], plataformas: &[PlatR], stats: &Map<String, Value>, favoritos: &'a Map<String, Value>,
                 excepciones: &Map<String, Value>, ahora: Option<f64>) -> Motor<'a> {
        let ahora = ahora.unwrap_or_else(|| chrono::Utc::now().timestamp_millis() as f64);
        let plats: HashMap<&str, &PlatR> = plataformas.iter().map(|p| (p.name.as_str(), p)).collect();
        let vacia = PlatR::default();

        // Rasgos de cada juego, calculados una vez.
        let mut r: Vec<Rasgos> = Vec::with_capacity(lista.len());
        for g in lista {
            let s = stats.get(&g.id).and_then(Value::as_object);
            let num = |k: &str| s.and_then(|m| m.get(k)).and_then(Value::as_f64).unwrap_or(0.0);
            let texto = |k: &str| s.and_then(|m| m.get(k)).and_then(Value::as_str).filter(|x| !x.is_empty());
            let p = g.platform.as_deref().and_then(|n| plats.get(n)).copied().unwrap_or(&vacia);
            let ultima = texto("lastAt").or(texto("last")).map(String::from).unwrap_or_else(|| g.last_played.clone());
            let favorito = match favoritos.get(&g.id) { Some(v) => *v == Value::Bool(true), None => g.lb_favorite };
            r.push(Rasgos {
                partidas: g.play_count + num("plays"),
                segundos: g.play_time + num("seconds"),
                ultima,
                generos: unicos(&g.genres),
                series: unicos(&g.series_list),
                dev: nombre_dev(&g.developer),
                titulo: norm_titulo(&g.title),
                gen: p.generation.filter(|x| *x != 0),
                cat: p.category.clone(),
                anio: g.year.filter(|x| *x != 0).or(p.year.filter(|x| *x != 0)),
                favorito,
                instalado: g.instalado,
                multi: g.modes.iter().any(|m| m == "Multijugador" || m == "Cooperativo") || g.max_players.is_some_and(|m| m > 1.0) || g.simultaneous || g.alternating,
                coop: g.modes.iter().any(|m| m == "Cooperativo"),
                calif: 0.0, q: 0.0, dim: None,
            });
        }
        let jugado_de_verdad = |x: &Rasgos| x.segundos >= CASI_NO_SEGUNDOS || x.partidas > CASI_NO_PARTIDAS;
        let titulos_jugados: HashSet<&str> = r.iter().filter(|x| jugado_de_verdad(x)).map(|x| x.titulo.as_str()).collect();
        // Candidatos: instalados, sin jugar o casi, y sin un título ya jugado en otra consola.
        let candidatos: Vec<usize> = (0..r.len())
            .filter(|&i| r[i].instalado && !jugado_de_verdad(&r[i]) && !titulos_jugados.contains(r[i].titulo.as_str())).collect();

        // Calificación ponderada por votos (0 a 5) y su factor (0 a 1, al cuadrado para que la diferencia entre 3,5 y 4,5 pese).
        let con_votos: Vec<&JuegoR> = lista.iter().filter(|g| g.community.is_some_and(|c| c != 0.0) && g.votes > 0.0).collect();
        let media = if con_votos.is_empty() { 3.5 } else { con_votos.iter().fold(0.0, |a, g| a + g.community.unwrap_or(0.0)) / con_votos.len() as f64 };
        let m = VOTOS_CONFIANZA;
        for (i, g) in lista.iter().enumerate() {
            let tiene_votos = g.community.is_some_and(|c| c != 0.0) && g.votes > 0.0;
            let mut c = if tiene_votos { (g.votes * g.community.unwrap_or(0.0) + m * media) / (g.votes + m) } else { media - 0.4 };
            if let Some(e) = g.stars.filter(|e| *e != 0.0) { c = (c + clamp(e, 0.0, 5.0)) / 2.0; }
            r[i].calif = c;
            r[i].q = (clamp(c, 0.0, 5.0) / 5.0).powi(2);
            r[i].dim = dimension(g, g.platform.as_deref().and_then(|n| plats.get(n)).copied(), excepciones);
        }

        let mut motor = Motor {
            lista, favoritos, r, candidatos, historial: Vec::new(), semillas: Vec::new(),
            afinidad: HashMap::new(), razon_afin: HashMap::new(), usados: HashSet::new(), usados_tit: HashSet::new(), compartir: false,
        };

        // Historial: peso de cada juego = tiempo jugado (con rendimientos decrecientes) × qué tan reciente, más favoritos.
        let dias_desde = |t: &str| fecha_ms(t).map(|ms| ((ahora - ms) / 86400000.0).max(0.0)).unwrap_or(365.0);
        let peso_hist = |x: &Rasgos| {
            let tiempo = (x.segundos / 60.0).ln_1p() + if x.partidas > 0.0 && x.segundos == 0.0 { 1.0 } else { 0.0 };
            let rec = (0.5f64.powf(dias_desde(&x.ultima) / VIDA_MEDIA_DIAS)).max(0.25);
            tiempo * rec + if x.favorito { 1.5 } else { 0.0 }
        };
        let mut historial: Vec<(usize, f64)> = (0..motor.r.len())
            .filter(|&i| { let x = &motor.r[i]; x.partidas > 0.0 || x.segundos > 0.0 || x.favorito })
            .map(|i| (i, peso_hist(&motor.r[i]))).filter(|(_, w)| *w > 0.0).collect();
        historial.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
        motor.semillas = historial.iter().take(SEMILLAS).copied().collect();
        motor.historial = historial;

        // Afinidad de cada candidato con todo el historial (0 a 1): mezcla del parecido más fuerte y del promedio.
        if !motor.semillas.is_empty() {
            let wmax = motor.semillas[0].1;
            let wsum = motor.semillas.iter().fold(0.0, |a, s| a + s.1);
            let mut top = 0.0f64;
            for &c in &motor.candidatos {
                let (mut mejor, mut mejor_razon, mut suma) = (0.0f64, String::new(), 0.0f64);
                for &(s, w) in &motor.semillas {
                    if s == c { continue; }
                    let p = motor.parecido(s, c);
                    let v = p.v * (w / wmax);
                    suma += p.v * w;
                    if v > mejor { mejor = v; mejor_razon = motor.razon_de(s, c, &p.partes); }
                }
                let a = 0.6 * mejor + 0.4 * (suma / wsum);
                motor.afinidad.insert(c, a);
                motor.razon_afin.insert(c, mejor_razon);
                if a > top { top = a; }
            }
            if top > 0.0 { for a in motor.afinidad.values_mut() { *a /= top; } }
        }
        motor
    }

    pub fn candidatos(&self) -> Vec<&str> { self.candidatos.iter().map(|&i| self.lista[i].id.as_str()).collect() }
    pub fn calificacion(&self, id: &str) -> Option<f64> { self.lista.iter().position(|g| g.id == id).map(|i| self.r[i].calif) }

    fn afin(&self, c: usize) -> f64 { self.afinidad.get(&c).copied().unwrap_or(0.0) }

    /// Parecido entre dos juegos (0 a 1) y sus partes (para la razón que se muestra).
    fn parecido(&self, a: usize, b: usize) -> Parecido {
        let (ra, rb) = (&self.r[a], &self.r[b]);
        let gi = ra.generos.iter().filter(|x| rb.generos.contains(x)).count();
        let gu = ra.generos.len() + rb.generos.len() - gi;
        let pg = if gu != 0 { gi as f64 / gu as f64 } else { 0.0 };
        let ps = if ra.series.iter().any(|x| rb.series.contains(x)) { 1.0 } else { 0.0 };
        let pd = if !ra.dev.is_empty() && ra.dev == rb.dev { 1.0 } else { 0.0 };
        let pp = if self.lista[a].platform == self.lista[b].platform { 1.0 }
            else if ra.gen.is_some() && ra.gen == rb.gen && ra.cat == rb.cat { 0.6 }
            else if !ra.cat.is_empty() && ra.cat == rb.cat { 0.3 } else { 0.0 };
        let pe = match (ra.anio, rb.anio) { (Some(x), Some(y)) => clamp(1.0 - ((x - y).abs() as f64) / 10.0, 0.0, 1.0), _ => 0.5 };
        let partes = Partes { genero: P_GENERO * pg, serie: P_SERIE * ps, desarrolladora: P_DESARROLLADORA * pd, plataforma: P_PLATAFORMA * pp, epoca: P_EPOCA * pe };
        Parecido { v: partes.genero + partes.serie + partes.desarrolladora + partes.plataforma + partes.epoca, partes }
    }

    fn razon_de(&self, a: usize, b: usize, p: &Partes) -> String {
        let (ra, rb) = (&self.r[a], &self.r[b]);
        if p.serie != 0.0 { return format!("Misma serie: {}", ra.series.iter().find(|x| rb.series.contains(x)).cloned().unwrap_or_default()); }
        if p.desarrolladora != 0.0 { return format!("De {}, como {}", titulo_dev(&self.lista[b].developer), self.lista[a].title); }
        if p.genero != 0.0 {
            let comunes: Vec<&str> = ra.generos.iter().filter(|x| rb.generos.contains(x)).map(String::as_str).collect();
            return format!("Como {}: {}", self.lista[a].title, comunes.join(", ").to_lowercase());
        }
        format!("Parecido a {}", self.lista[a].title)
    }

    fn razon_calif(&self, i: usize) -> String {
        let g = &self.lista[i];
        match g.community {
            Some(c) if c != 0.0 && g.votes != 0.0 => format!("{} de 5 · {} votos", fmt1(c), js_num(g.votes)),
            _ => "Sin calificación de la comunidad".to_string(),
        }
    }

    /// Arma una fila: ordena, quita repetidos (mismo título, más de N por serie, ya usados en otra fila) y corta.
    fn fila(&mut self, mut items: Vec<Item>, n: usize) -> Vec<Elegido> {
        items.sort_by(|a, b| {
            let d = b.puntaje - a.puntaje;
            if d != 0.0 && !d.is_nan() { if d > 0.0 { Ordering::Greater } else { Ordering::Less } }
            else { orden::comparar(&self.lista[a.r].title, &self.lista[b.r].title) }
        });
        let mut out: Vec<Elegido> = Vec::new();
        let mut por_serie: HashMap<&str, usize> = HashMap::new();
        let mut titulos: HashSet<&str> = HashSet::new();
        for it in &items {
            if out.len() >= n { break; }
            let x = &self.r[it.r];
            let id = &self.lista[it.r].id;
            if self.compartir && (self.usados.contains(id) || self.usados_tit.contains(&x.titulo)) { continue; }
            if titulos.contains(x.titulo.as_str()) { continue; }
            if x.series.iter().any(|s| por_serie.get(s.as_str()).copied().unwrap_or(0) >= MAX_POR_SERIE) { continue; }
            for s in &x.series { *por_serie.entry(s.as_str()).or_insert(0) += 1; }
            titulos.insert(x.titulo.as_str());
            let razon = if it.razon.is_empty() { self.razon_calif(it.r) } else { it.razon.clone() };
            out.push(Elegido { id: id.clone(), puntaje: (it.puntaje * 1000.0).round() / 1000.0, razon });
        }
        if self.compartir {
            for x in &out {
                let i = self.lista.iter().position(|g| g.id == x.id).unwrap_or(0);
                self.usados.insert(x.id.clone());
                self.usados_tit.insert(self.r[i].titulo.clone());
            }
        }
        out
    }

    /// Juego más reciente del historial (como Recientes: lastAt o last). Si no hay partidas, el favorito con más peso.
    fn ultimo_jugado(&self) -> Option<usize> {
        let mut jugados: Vec<usize> = (0..self.r.len()).filter(|&i| { let x = &self.r[i]; !x.ultima.is_empty() && (x.partidas > 0.0 || x.segundos > 0.0) }).collect();
        if !jugados.is_empty() {
            jugados.sort_by(|&a, &b| self.r[b].ultima.cmp(&self.r[a].ultima));
            return Some(jugados[0]);
        }
        self.historial.iter().find(|(i, _)| self.r[*i].favorito).map(|(i, _)| *i)
    }

    // 1. Porque jugaste (último juego): parecido con ese juego × calificación. Sin parecido mínimo no entra.
    pub fn porque_jugaste(&mut self, n: usize) -> Option<Fila> {
        let s = self.ultimo_jugado()?;
        let mut items = Vec::new();
        for &c in &self.candidatos {
            if c == s || self.r[c].titulo == self.r[s].titulo { continue; }
            let p = self.parecido(s, c);
            if p.v < 0.3 { continue; }
            // 1.6.3: parecido solo por género pide más parecido y buena calificación.
            if p.partes.serie == 0.0 && p.partes.desarrolladora == 0.0
                && (p.v < SOLO_GENERO_PARECIDO || !self.lista[c].community.is_some_and(|x| x >= SOLO_GENERO_CALIF)) { continue; }
            // 1.6.2: si uno es 2D y el otro 3D, pesa menos. Misma serie: no se castiga (1.6.3).
            let otra = if self.r[s].dim.is_some() && self.r[c].dim.is_some() && self.r[s].dim != self.r[c].dim && p.partes.serie == 0.0 { OTRA_DIMENSION } else { 1.0 };
            items.push(Item { r: c, puntaje: p.v * self.r[c].q * otra, razon: self.razon_de(s, c, &p.partes) });
        }
        let juegos = self.fila(items, n);
        let jugado = self.r[s].partidas > 0.0 || self.r[s].segundos > 0.0;
        if juegos.is_empty() { return None; }
        let titulo = format!("{}{}", if jugado { "Porque jugaste " } else { "Porque te gusta " }, self.lista[s].title);
        Some(Fila { id: "porque".into(), titulo, semilla: Some(self.lista[s].id.clone()), juegos })
    }

    // 2. Para ti: todo el historial (pesando tiempo jugado y lo reciente). Sin historial, solo calificación.
    pub fn para_ti(&mut self, n: usize) -> Option<Fila> {
        let hay = !self.semillas.is_empty();
        let items: Vec<Item> = self.candidatos.iter().map(|&c| Item {
            r: c, puntaje: if hay { (0.25 + 0.75 * self.afin(c)) * self.r[c].q } else { self.r[c].q },
            razon: self.razon_afin.get(&c).cloned().unwrap_or_default(),
        }).collect();
        let juegos = self.fila(items, n);
        if juegos.is_empty() { None } else { Some(Fila { id: "parati".into(), titulo: "Para ti".into(), semilla: None, juegos }) }
    }

    // 3. Para jugar acompañado: multijugador o cooperativo (cooperativo pesa un poco más).
    pub fn acompanado(&mut self, n: usize) -> Option<Fila> {
        let items: Vec<Item> = self.candidatos.iter().filter(|&&c| self.r[c].multi).map(|&c| {
            let g = &self.lista[c];
            let mas = g.max_players.is_some_and(|m| m > 1.0);
            let hasta = js_num(g.max_players.unwrap_or(0.0));
            let razon = if self.r[c].coop { format!("Cooperativo{}", if mas { format!(", hasta {hasta} jugadores") } else { String::new() }) }
                else if mas { format!("Hasta {hasta} jugadores") } else { "Multijugador".to_string() };
            Item { r: c, puntaje: (0.35 + 0.65 * self.afin(c)) * self.r[c].q * if self.r[c].coop { 1.15 } else { 1.0 }, razon }
        }).collect();
        let juegos = self.fila(items, n);
        if juegos.is_empty() { None } else { Some(Fila { id: "acompanado".into(), titulo: "Para jugar acompañado".into(), semilla: None, juegos }) }
    }

    // 4 y 5. En 3D / en 2D (deducido; ver `dimension`).
    pub fn en_3d(&mut self, n: usize) -> Option<Fila> { self.por_dimension(Dim::D3, "En 3D", n) }
    pub fn en_2d(&mut self, n: usize) -> Option<Fila> { self.por_dimension(Dim::D2, "En 2D", n) }
    fn por_dimension(&mut self, d: Dim, titulo: &str, n: usize) -> Option<Fila> {
        let items: Vec<Item> = self.candidatos.iter().filter(|&&c| self.r[c].dim == Some(d)).map(|&c| Item {
            r: c, puntaje: (0.35 + 0.65 * self.afin(c)) * self.r[c].q, razon: self.razon_afin.get(&c).cloned().unwrap_or_default(),
        }).collect();
        let juegos = self.fila(items, n);
        if juegos.is_empty() { None } else { Some(Fila { id: d.texto().into(), titulo: titulo.into(), semilla: None, juegos }) }
    }

    // 6. Joyas que no has tocado: ninguna partida; los mejor calificados con votos suficientes.
    pub fn joyas(&mut self, n: usize) -> Option<Fila> {
        let sin_tocar: Vec<usize> = self.candidatos.iter().copied().filter(|&c| {
            let g = &self.lista[c];
            self.r[c].partidas == 0.0 && self.r[c].segundos == 0.0 && g.community.is_some_and(|x| x != 0.0) && g.votes > 0.0
        }).collect();
        let min_votos = if sin_tocar.iter().filter(|&&c| self.lista[c].votes >= 10.0).count() >= 5 { 10.0 } else { 3.0 };
        let items: Vec<Item> = sin_tocar.iter().filter(|&&c| self.lista[c].votes >= min_votos)
            .map(|&c| Item { r: c, puntaje: self.r[c].q * (0.9 + 0.1 * self.afin(c)), razon: String::new() }).collect();
        let juegos = self.fila(items, n);
        if juegos.is_empty() { None } else { Some(Fila { id: "joyas".into(), titulo: "Joyas que no has tocado".into(), semilla: None, juegos }) }
    }

    // 7. Más de tus series favoritas: series con más tiempo jugado o marcadas como favoritas.
    pub fn series(&mut self, n: usize) -> Option<Fila> {
        let mut peso: Vec<(String, f64)> = Vec::new();
        let mut sumar = |peso: &mut Vec<(String, f64)>, s: &str, w: f64| match peso.iter_mut().find(|(k, _)| k == s) {
            Some(e) => e.1 += w, None => peso.push((s.to_string(), w)),
        };
        for &(i, w) in &self.historial { for s in &self.r[i].series { sumar(&mut peso, s, w); } }
        for (k, v) in self.favoritos { if *v == Value::Bool(true) { if let Some(s) = k.strip_prefix("s:") { sumar(&mut peso, s, 2.0); } } }
        if peso.is_empty() { return None; }
        let max = peso.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.1));
        let valor = |s: &str| peso.iter().find(|(k, _)| k == s).map(|p| p.1).unwrap_or(0.0);
        let mut items = Vec::new();
        for &c in &self.candidatos {
            let (mut mejor, mut cual) = (0.0f64, "");
            for s in &self.r[c].series { let p = valor(s); if p > mejor { mejor = p; cual = s; } }
            if mejor > 0.0 { items.push(Item { r: c, puntaje: (0.5 * mejor / max + 0.5) * self.r[c].q, razon: format!("Serie {cual}") }); }
        }
        let juegos = self.fila(items, n);
        if juegos.is_empty() { None } else { Some(Fila { id: "series".into(), titulo: "Más de tus series favoritas".into(), semilla: None, juegos }) }
    }

    // 8. Partidas cortas: plataformas de arcade y géneros de partida rápida. Solo si hay suficientes.
    pub fn cortas(&mut self, n: usize) -> Option<Fila> {
        let items: Vec<Item> = self.candidatos.iter().filter(|&&c| {
            let x = &self.r[c];
            x.cat == "Arcade" || x.generos.iter().any(|g| g == "Pinball" || g == "Laberinto")
        }).map(|&c| Item { r: c, puntaje: (0.35 + 0.65 * self.afin(c)) * self.r[c].q, razon: String::new() }).collect();
        if items.len() < MIN_CORTAS { return None; }
        let juegos = self.fila(items, n);
        if juegos.len() >= MIN_CORTAS { Some(Fila { id: "cortas".into(), titulo: "Partidas cortas".into(), semilla: None, juegos }) } else { None }
    }

    /// Todas las filas en el orden de la pantalla, sin las vacías. Un juego no se repite entre filas.
    pub fn todas(&mut self, n: usize) -> Vec<Fila> {
        self.usados.clear(); self.usados_tit.clear(); self.compartir = true;
        let filas: Vec<Fila> = [
            self.porque_jugaste(n), self.para_ti(n), self.acompanado(n), self.en_3d(n), self.en_2d(n), self.joyas(n), self.series(n), self.cortas(n),
        ].into_iter().flatten().collect();
        self.compartir = false; self.usados.clear(); self.usados_tit.clear();
        filas
    }

    pub fn parecido_entre(&self, a: &str, b: &str) -> Option<f64> {
        let i = self.lista.iter().position(|g| g.id == a)?;
        let j = self.lista.iter().position(|g| g.id == b)?;
        Some(self.parecido(i, j).v)
    }
}

pub fn por_fila() -> usize { POR_FILA }

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering as O};

    fn plats() -> Vec<PlatR> {
        let p = |n: &str, c: &str, g: Option<i64>, y: i64| PlatR { name: n.into(), category: c.into(), generation: g, year: Some(y) };
        vec![p("Sega Genesis", "Consoles", Some(4), 1988), p("Super Nintendo Entertainment System", "Consoles", Some(4), 1990),
            p("Nintendo 64", "Consoles", Some(5), 1996), p("Sega Saturn", "Consoles", Some(5), 1994), p("Sony Playstation", "Consoles", Some(5), 1994),
            p("Arcade 90's", "Arcade", None, 1990)]
    }

    static N: AtomicUsize = AtomicUsize::new(0);
    /// Juego con los campos que deja `normalizeGame` (solo los que usa el motor).
    struct J(JuegoR);
    impl J {
        fn nuevo(titulo: &str) -> J {
            J(JuegoR { id: format!("j{}", N.fetch_add(1, O::Relaxed) + 1), title: titulo.into(), platform: Some("Sega Genesis".into()), year: Some(1992),
                genres: vec!["Plataformas".into()], developer: "Sega".into(), modes: vec!["Un jugador".into()], max_players: Some(1.0),
                community: Some(4.0), votes: 100.0, instalado: true, ..Default::default() })
        }
        fn id(mut self, v: &str) -> J { self.0.id = v.into(); self }
        fn plat(mut self, v: &str) -> J { self.0.platform = Some(v.into()); self }
        fn anio(mut self, v: i64) -> J { self.0.year = Some(v); self }
        fn generos(mut self, v: &[&str]) -> J { self.0.genres = v.iter().map(|x| x.to_string()).collect(); self }
        fn dev(mut self, v: &str) -> J { self.0.developer = v.into(); self }
        fn serie(mut self, v: &[&str]) -> J { self.0.series_list = v.iter().map(|x| x.to_string()).collect(); self }
        fn modos(mut self, v: &[&str], max: f64) -> J { self.0.modes = v.iter().map(|x| x.to_string()).collect(); self.0.max_players = Some(max); self }
        fn calif(mut self, c: Option<f64>, votos: f64) -> J { self.0.community = c; self.0.votes = votos; self }
        fn estrellas(mut self, v: f64) -> J { self.0.stars = Some(v); self }
        fn jugado(mut self, segundos: f64, partidas: f64) -> J { self.0.play_time = segundos; self.0.play_count = partidas; self }
        fn no_instalado(mut self) -> J { self.0.instalado = false; self }
        fn j(self) -> JuegoR { self.0 }
    }
    fn stats(v: Value) -> Map<String, Value> { v.as_object().cloned().unwrap_or_default() }
    fn ahora(f: &str) -> Option<f64> { Some(chrono::NaiveDate::parse_from_str(f, "%Y-%m-%d").unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis() as f64) }
    fn ids(f: &Option<Fila>) -> Vec<String> { f.as_ref().map(|f| f.juegos.iter().map(|x| x.id.clone()).collect()).unwrap_or_default() }
    fn motor<'a>(juegos: &'a [JuegoR], st: &Map<String, Value>, fav: &'a Map<String, Value>) -> Motor<'a> {
        Motor::crear(juegos, &plats(), st, fav, &Map::new(), ahora("2026-11-22"))
    }
    fn sin() -> Map<String, Value> { Map::new() }

    #[test]
    fn calificacion_ponderada_pocos_votos_pesan_menos() {
        let juegos = vec![J::nuevo("Muchos votos").id("a").calif(Some(4.5), 500.0).j(), J::nuevo("Dos votos").id("b").calif(Some(5.0), 2.0).j(),
            J::nuevo("Sin votos").id("c").calif(None, 0.0).j(), J::nuevo("Relleno").calif(Some(3.0), 50.0).j()];
        let fav = sin();
        let m = motor(&juegos, &sin(), &fav);
        assert!(m.calificacion("a") > m.calificacion("b"), "4,5 con 500 votos va antes que 5,0 con 2");
        assert!(m.calificacion("b") > m.calificacion("c"), "sin calificación queda abajo");
        // Las estrellas de la persona cuentan la mitad.
        let uno = vec![J::nuevo("Con estrellas").id("d").calif(Some(3.0), 1000.0).estrellas(5.0).j()];
        let m2 = motor(&uno, &sin(), &fav);
        assert!((m2.calificacion("d").unwrap() - 4.0).abs() < 0.05);
    }

    #[test]
    fn candidatos_instalados_sin_jugar_o_casi_sin_el_mismo_titulo_en_otra_consola() {
        let juegos = vec![
            J::nuevo("Jugado mucho").id("jug").jugado(3.0 * 3600.0, 5.0).j(),
            J::nuevo("Jugado mucho (Japan)").id("port").plat("Super Nintendo Entertainment System").j(), // mismo título, otra versión
            J::nuevo("Casi no").id("casi").jugado(5.0 * 60.0, 1.0).j(),
            J::nuevo("Muchas partidas cortas").id("muchas").jugado(60.0, 3.0).j(),
            J::nuevo("No instalado").id("noinst").no_instalado().j(),
            J::nuevo("Nuevo").id("nuevo").j(),
        ];
        let fav = sin();
        let m = motor(&juegos, &stats(json!({ "nuevo": { "plays": 0, "seconds": 0, "last": "" } })), &fav);
        let mut c = m.candidatos(); c.sort();
        assert_eq!(c, vec!["casi", "nuevo"]);
        // Las partidas de Pandora (estadisticas.json) se suman a las de LaunchBox.
        let m2 = motor(&juegos, &stats(json!({ "casi": { "plays": 1, "seconds": 40 * 60, "last": "2026-11-01" } })), &fav);
        assert!(!m2.candidatos().contains(&"casi"));
    }

    #[test]
    fn porque_jugaste_sale_del_ultimo_prefiere_la_misma_serie_y_respeta_el_parecido_minimo() {
        let juegos = vec![
            J::nuevo("Sonic the Hedgehog").id("s1").serie(&["Sonic"]).jugado(7200.0, 3.0).j(),
            J::nuevo("Streets of Rage").id("sor").generos(&["Beat 'em up"]).jugado(3600.0, 2.0).j(),
            J::nuevo("Sonic the Hedgehog 2").id("s2").serie(&["Sonic"]).j(),
            J::nuevo("Sonic 3").id("s3").serie(&["Sonic"]).j(),
            J::nuevo("Sonic & Knuckles").id("s4").serie(&["Sonic"]).j(),
            J::nuevo("Ristar").id("ris").j(),
            J::nuevo("Golden Axe").id("ga").generos(&["Beat 'em up"]).j(),
            J::nuevo("Simulador lejano").id("lejos").plat("Nintendo 64").anio(2001).generos(&["Simulador de vuelo"]).dev("Otra").j(),
        ];
        let st = stats(json!({ "s1": { "plays": 1, "seconds": 100, "last": "2026-11-20", "lastAt": "2026-11-20T20:00:00Z" }, "sor": { "plays": 1, "seconds": 100, "last": "2026-11-19" } }));
        let fav = sin();
        let mut m = motor(&juegos, &st, &fav);
        let f = m.porque_jugaste(20).unwrap();
        assert_eq!(f.titulo, "Porque jugaste Sonic the Hedgehog");
        assert_eq!(f.semilla.as_deref(), Some("s1"));
        assert!(["s2", "s3", "s4"].contains(&f.juegos[0].id.as_str()), "primero uno de la serie");
        assert!(f.juegos[0].razon.starts_with("Misma serie"));
        let ids: Vec<&str> = f.juegos.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids.iter().filter(|x| ["s2", "s3", "s4"].contains(x)).count(), 2, "máximo 2 por serie");
        assert!(ids.contains(&"ris"));
        assert!(!ids.contains(&"lejos"), "sin parecido mínimo no entra");
        assert!(!ids.contains(&"s1") && !ids.contains(&"sor"), "no recomienda lo ya jugado");
    }

    #[test]
    fn poco_historial_para_ti_ordena_por_calificacion_y_un_favorito_sirve_de_semilla() {
        let juegos = vec![J::nuevo("Malo").id("m").calif(Some(2.5), 100.0).j(), J::nuevo("Bueno").id("b").calif(Some(4.8), 300.0).j(),
            J::nuevo("Medio").id("x").calif(Some(3.8), 100.0).j()];
        let fav = sin();
        let mut m = motor(&juegos, &sin(), &fav);
        assert!(m.porque_jugaste(20).is_none());
        assert_eq!(ids(&m.para_ti(20)), vec!["b", "x", "m"]);
        let mut con = juegos.clone();
        let mut f1 = J::nuevo("Favorito").id("f").serie(&["Saga"]).j(); f1.lb_favorite = true;
        con.push(f1);
        con.push(J::nuevo("Favorito 2").id("f2").serie(&["Saga"]).j());
        let mut m2 = motor(&con, &sin(), &fav);
        let f = m2.porque_jugaste(20).unwrap();
        assert_eq!(f.titulo, "Porque te gusta Favorito");
        // Parecido × calificación: «Bueno» puede ir antes que el de la serie, pero el de la serie trae su razón.
        assert!(f.juegos.iter().find(|x| x.id == "f2").unwrap().razon.starts_with("Misma serie"));
    }

    #[test]
    fn para_ti_pesa_el_tiempo_jugado() {
        let snes = "Super Nintendo Entertainment System";
        let juegos = vec![
            J::nuevo("RPG eterno").id("rpg").generos(&["RPG"]).dev("Square").jugado(80.0 * 3600.0, 40.0).plat(snes).j(),
            J::nuevo("Plataformas breve").id("pl").generos(&["Plataformas"]).jugado(25.0 * 60.0, 3.0).j(),
            J::nuevo("Otro RPG").id("rpg2").generos(&["RPG"]).dev("Square").plat(snes).calif(Some(4.0), 100.0).j(),
            J::nuevo("Otro plataformas").id("pl2").generos(&["Plataformas"]).calif(Some(4.0), 100.0).j(),
        ];
        let fav = sin();
        let mut m = motor(&juegos, &sin(), &fav);
        assert_eq!(ids(&m.para_ti(20)), vec!["rpg2", "pl2"]);
    }

    #[test]
    fn acompanado_joyas_y_cortas() {
        let juegos = vec![
            J::nuevo("Coop").id("coop").modos(&["Cooperativo"], 2.0).j(),
            J::nuevo("Versus").id("vs").modos(&["Multijugador"], 4.0).j(),
            J::nuevo("Solo").id("solo").j(),
            J::nuevo("Joya").id("joya").calif(Some(4.9), 400.0).j(),
            J::nuevo("Joya con 1 voto").id("joya1").calif(Some(5.0), 1.0).j(),
            J::nuevo("Probado").id("probado").calif(Some(4.9), 400.0).jugado(120.0, 1.0).j(),
        ];
        let fav = sin();
        let mut m = motor(&juegos, &sin(), &fav);
        let mut a = ids(&m.acompanado(20)); a.sort();
        assert_eq!(a, vec!["coop", "vs"]);
        let f = m.acompanado(20).unwrap();
        assert!(f.juegos.iter().find(|x| x.id == "coop").unwrap().razon.contains("Cooperativo"));
        let j = ids(&m.joyas(20));
        assert_eq!(j[0], "joya");
        assert!(!j.contains(&"probado".to_string()), "joyas: solo sin ninguna partida");
        assert!(!j.contains(&"joya1".to_string()), "joyas: con pocos votos no entra");
        assert!(m.candidatos().contains(&"probado"), "pero «casi no jugado» sí es candidato en las demás filas");
        // Cortas: solo si hay al menos 5.
        assert!(m.cortas(20).is_none());
        let mut todos = juegos.clone();
        for i in 0..6 { todos.push(J::nuevo(&format!("Arcade {i}")).id(&format!("a{i}")).plat("Arcade 90's").generos(&["Disparos"]).j()); }
        let mut m3 = motor(&todos, &sin(), &fav);
        assert_eq!(m3.cortas(20).unwrap().juegos.len(), 6);
    }

    fn dim(titulo: &str, plataforma: &str, generos: &[&str], anio: Option<i64>, exc: &Map<String, Value>) -> Option<Dim> {
        let p = plats().into_iter().find(|x| x.name == plataforma);
        let g = JuegoR { id: "x".into(), title: titulo.into(), platform: Some(plataforma.into()), genres: generos.iter().map(|x| x.to_string()).collect(), year: anio, ..Default::default() };
        dimension(&g, p.as_ref(), exc)
    }

    #[test]
    fn dos_d_y_tres_d_plataforma_genero_y_excepciones() {
        let e = sin();
        let snes = "Super Nintendo Entertainment System";
        assert_eq!(dim("Super Mario World", snes, &["Plataformas"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Star Fox", snes, &["Disparos"], None, &e), Some(Dim::D3));
        assert_eq!(dim("Super Mario 64", "Nintendo 64", &["Plataformas"], None, &e), Some(Dim::D3));
        assert_eq!(dim("Puzzle Fighter", "Sega Saturn", &["Puzle"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Gran Turismo", "Sony Playstation", &["Carreras"], None, &e), Some(Dim::D3));
        assert_eq!(dim("Castlevania: Symphony of the Night", "Sony Playstation", &["Acción"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Tekken 3", "Sony Playstation", &["Pelea"], None, &e), Some(Dim::D3));
        assert_eq!(dim("Darkstalkers 3", "Sony Playstation", &["Pelea"], None, &e), Some(Dim::D2));
        // Las excepciones de la persona mandan (por id o por título).
        assert_eq!(dim("Super Mario World", snes, &["Plataformas"], None, &stats(json!({ "x": "3d" }))), Some(Dim::D3));
        assert_eq!(dim("Sonic R", "Sega Saturn", &["Carreras"], None, &stats(json!({ "t:sonic r": "2d" }))), Some(Dim::D2));
        // Un título que empieza igual pero es otra palabra no cuenta («Doomsday» no es Doom).
        assert_eq!(dim("Doomsday Warrior", snes, &["Pelea"], None, &e), Some(Dim::D2));
        let g = JuegoR { title: "X".into(), platform: Some("Desconocida".into()), ..Default::default() };
        assert_eq!(dimension(&g, Some(&PlatR::default()), &e), None);
    }

    #[test]
    fn dos_d_y_tres_d_errores_encontrados_con_la_biblioteca_real() {
        let e = sin();
        assert_eq!(dim("Doom Troopers", "Sega Genesis", &["Plataformas", "Disparos"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Metal Slug 3D", "Sony Playstation 2", &["Disparos"], None, &e), Some(Dim::D3));
        assert_eq!(dim("Metal Slug X", "Arcade 90's", &["Disparos"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Rayman", "Sony Playstation", &["Plataformas"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Rayman 2: The Great Escape", "Sony Playstation", &["Plataformas"], None, &e), Some(Dim::D3));
        // «Puzle» con Acción o Aventura en consola 3D sigue siendo 3D; solo puzle sí es 2D.
        assert_eq!(dim("Banjo-Kazooie", "Nintendo 64", &["Aventura", "Plataformas", "Puzle"], None, &e), Some(Dim::D3));
        assert_eq!(dim("The Legacy of Kain: Blood Omen 2", "Sony Playstation 2", &["Acción", "Terror", "Puzle"], None, &e), Some(Dim::D3));
        assert_eq!(dim("World of Goo", "Nintendo Wii", &["Puzle"], None, &e), Some(Dim::D2));
        // Juegos 3D convertidos a consolas 2D.
        assert_eq!(dim("Tomb Raider", "Nintendo Game Boy Color", &["Acción"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Virtua Fighter 2", "Sega Genesis", &["Pelea"], None, &e), Some(Dim::D2));
        assert_eq!(dim("Tomb Raider", "Windows", &["Acción"], Some(1996), &e), Some(Dim::D3));
        // Windows: indies 2D recientes.
        assert_eq!(dim("Stardew Valley", "Windows", &["RPG"], Some(2016), &e), Some(Dim::D2));
        assert_eq!(dim("Blasphemous 2", "Windows", &["Acción", "Plataformas"], Some(2023), &e), Some(Dim::D2));
        assert_eq!(dim("Portal 2", "Windows", &["Plataformas", "Puzle"], Some(2011), &e), Some(Dim::D3));
        assert_eq!(dim("Elden Ring", "Windows", &["Acción", "RPG"], Some(2022), &e), Some(Dim::D3));
        // «Legend of Zelda, The: …» es el mismo título que «The Legend of Zelda: …».
        assert_eq!(norm_titulo("Legend of Zelda, The: Link's Awakening DX"), norm_titulo("The Legend of Zelda: Link's Awakening DX"));
    }

    #[test]
    fn porque_jugaste_un_2d_pesa_menos_tras_un_juego_3d() {
        let g = &["Disparos"];
        let visto = J::nuevo("Shooter 3D").id("s").plat("Nintendo 64").generos(g).j();
        // Los dos en la misma consola, mismo género y calificación: solo cambia 2D/3D (Star Fox es 3D por excepción).
        // Sin el ajuste, «Otro 2D» iría primero por orden alfabético.
        let snes = "Super Nintendo Entertainment System";
        let otro3 = J::nuevo("Star Fox").id("a").plat(snes).generos(g).j();
        let otro2 = J::nuevo("Otro 2D").id("b").plat(snes).generos(g).j();
        let juegos = vec![visto, otro3, otro2];
        let fav = sin();
        let mut m = motor(&juegos, &stats(json!({ "s": { "plays": 5, "seconds": 3600, "last": "2026-11-01" } })), &fav);
        assert_eq!(ids(&m.porque_jugaste(20)), vec!["a", "b"]);
    }

    #[test]
    fn filas_maximo_2_por_serie_sin_repetir_entre_filas_y_en_orden() {
        let mut juegos = vec![J::nuevo("Sonic").id("hist").serie(&["Sonic"]).jugado(7200.0, 4.0).modos(&["Multijugador"], 2.0).j()];
        for i in 0..6 { juegos.push(J::nuevo(&format!("Sonic {}", i + 2)).serie(&["Sonic"]).modos(&["Multijugador"], 2.0).calif(Some(4.5), 100.0).j()); }
        for i in 0..150 {
            juegos.push(J::nuevo(&format!("Otro {i}")).generos(&[if i % 2 == 1 { "Plataformas" } else { "Acción" }])
                .calif(Some(3.0 + (i % 10) as f64 / 5.0), 100.0).plat(if i % 3 != 0 { "Sega Genesis" } else { "Nintendo 64" }).j());
        }
        let fav = sin();
        let mut m = motor(&juegos, &stats(json!({ "hist": { "plays": 1, "seconds": 10, "last": "2026-11-21" } })), &fav);
        let filas = m.todas(10);
        let orden = ["porque", "parati", "acompanado", "3d", "2d", "joyas", "series", "cortas"];
        let got: Vec<&str> = filas.iter().map(|f| f.id.as_str()).collect();
        let esperado: Vec<&str> = orden.iter().copied().filter(|k| got.contains(k)).collect();
        assert_eq!(got, esperado, "en el orden de la pantalla");
        for k in ["porque", "parati", "acompanado", "3d", "2d", "joyas"] { assert!(got.contains(&k), "falta {k}"); }
        let mut vistos = HashSet::new();
        for f in &filas {
            assert!(f.juegos.len() <= 10);
            let por_serie = f.juegos.iter().filter(|x| juegos.iter().find(|g| g.id == x.id).unwrap().series_list.contains(&"Sonic".to_string())).count();
            assert!(por_serie <= 2, "{}: {por_serie} de Sonic", f.id);
            for x in &f.juegos { assert!(vistos.insert(x.id.clone()), "{} repetido en {}", x.id, f.id); }
            for w in f.juegos.windows(2) { assert!(w[0].puntaje >= w[1].puntaje); }
            assert!(f.juegos.iter().all(|x| !x.razon.is_empty()));
        }
        // Las filas sueltas no se quitan juegos entre sí; solo todas() lo hace.
        let mut m2 = motor(&juegos, &stats(json!({ "hist": { "plays": 1, "seconds": 10, "last": "2026-11-21" } })), &fav);
        let suelta = m2.para_ti(10).unwrap().juegos.len();
        assert!(suelta >= filas[1].juegos.len());
    }

    #[test]
    fn biblioteca_grande_20000_juegos_en_menos_de_3_s() {
        let generos = ["Plataformas", "RPG", "Acción", "Pelea", "Carreras", "Puzle", "Disparos", "Deportes"];
        let p = plats();
        let juegos: Vec<JuegoR> = (0..20000usize).map(|i| {
            let mut j = J::nuevo(&format!("Juego {i}")).id(&format!("g{i}")).plat(&p[i % p.len()].name)
                .generos(&[generos[i % 8], generos[(i * 7) % 8]]).dev(&format!("Dev {}", i % 300))
                .calif(Some(2.0 + (i % 30) as f64 / 10.0), (i % 500) as f64).anio(1985 + (i % 25) as i64)
                .modos(if i % 4 != 0 { &["Un jugador"] } else { &["Multijugador"] }, if i % 4 != 0 { 1.0 } else { 2.0 });
            if i % 5 == 0 { j = j.serie(&[&format!("Serie {}", i % 400)]); }
            if i % 97 == 0 { j = j.jugado(3600.0 * (i % 7 + 1) as f64, 2.0); }
            j.j()
        }).collect();
        let fav = sin();
        let t0 = std::time::Instant::now();
        let filas = Motor::crear(&juegos, &p, &stats(json!({ "g0": { "plays": 1, "seconds": 1000, "last": "2026-11-21" } })), &fav, &sin(), ahora("2026-11-22")).todas(20);
        let ms = t0.elapsed().as_millis();
        assert!(filas.len() >= 6);
        assert!(ms < 3000, "tardó {ms} ms");
    }

    #[test]
    fn un_mismo_titulo_no_sale_en_dos_filas_con_otro_nombre() {
        let gbc = "Nintendo Game Boy Color";
        let juegos = vec![
            J::nuevo("Legend of Zelda, The: Link's Awakening DX").id("z1").plat(gbc).generos(&["Aventura"]).calif(Some(4.9), 500.0).j(),
            J::nuevo("The Legend of Zelda: Link's Awakening DX").id("z2").plat(gbc).generos(&["Aventura"]).calif(Some(4.8), 400.0).j(),
            J::nuevo("Otro").id("o").plat(gbc).generos(&["Aventura"]).calif(Some(4.0), 100.0).j(),
        ];
        let fav = sin();
        let filas = motor(&juegos, &sin(), &fav).todas(10);
        let tit: Vec<String> = filas.iter().flat_map(|f| f.juegos.iter().map(|x| norm_titulo(&juegos.iter().find(|g| g.id == x.id).unwrap().title))).collect();
        let unicos: HashSet<&String> = tit.iter().collect();
        assert_eq!(unicos.len(), tit.len());
    }

    #[test]
    fn hades_hades_ii_y_cult_of_the_lamb_son_2d() {
        let e = sin();
        for plat in ["Windows", "Nintendo Switch", "Sony Playstation 4"] {
            for t in ["Hades", "Hades II", "Cult of the Lamb"] { assert_eq!(dim(t, plat, &["Acción", "RPG"], Some(2020), &e), Some(Dim::D2), "{t} en {plat}"); }
        }
        assert_eq!(dim("Hades' Star", "Nintendo Switch", &["Acción", "RPG"], Some(2020), &e), Some(Dim::D3));
    }

    #[test]
    fn porque_jugaste_no_mete_parecidos_solo_por_genero_si_son_flojos_y_la_misma_serie_no_se_castiga() {
        let g = &["Disparos", "Plataformas"];
        let arcade = "Arcade 90's";
        let visto = J::nuevo("Metal Slug X").id("v").anio(1999).plat(arcade).generos(g).serie(&["Metal Slug"]).dev("SNK").calif(Some(4.5), 100.0).j();
        let viejo = J::nuevo("Viejo famoso").id("f").dev("Nintendo").anio(1987).plat("Nintendo Entertainment System").generos(g).calif(Some(4.9), 900.0).j();
        let malo = J::nuevo("Mal calificado").id("b").dev("Otro").anio(1999).plat(arcade).generos(g).calif(Some(3.5), 30.0).j();
        let bueno = J::nuevo("Bueno de la época").id("g").dev("Otro").anio(1998).plat(arcade).generos(g).calif(Some(4.3), 200.0).j();
        let serie3d = J::nuevo("Metal Slug 3D").id("s").plat("Sony Playstation 2").generos(&["Disparos"]).serie(&["Metal Slug"]).dev("SNK").calif(Some(3.0), 20.0).j();
        let juegos = vec![visto, viejo, malo, bueno, serie3d];
        let fav = sin();
        let mut m = motor(&juegos, &stats(json!({ "v": { "plays": 5, "seconds": 3600, "last": "2026-11-01" } })), &fav);
        let f = ids(&m.porque_jugaste(20));
        assert!(!f.contains(&"f".to_string()), "muy distinto en época y solo género");
        assert!(!f.contains(&"b".to_string()), "solo género y mal calificado");
        assert!(f.contains(&"g".to_string()), "solo género pero bueno y de la época");
        assert!(f.contains(&"s".to_string()), "la misma serie entra aunque sea 3D y con poca calificación");
    }

    #[test]
    fn numeros_como_en_javascript() {
        assert_eq!(fmt1(4.5), "4,5");
        assert_eq!(fmt1(4.0), "4");
        assert_eq!(js_num(1234.0), "1234");
        assert_eq!(nombre_dev("Capcom, Ltd."), "capcom");
        assert_eq!(nombre_dev("Capcom Co., Ltd."), "capcom co."); // como en JavaScript: solo se quita un sufijo
        assert_eq!(nombre_dev("Capcom (Japan)"), "capcom");
        assert_eq!(fecha_ms("2026-02-20T10:00:00.000Z"), Some(1771581600000.0));
        assert_eq!(fecha_ms("2026-02-20"), Some(1771545600000.0));
        assert_eq!(fecha_ms("nada"), None);
    }
}
