// Normalización de metadatos de LaunchBox: géneros y modos en español, generaciones y el juego normalizado.
// Traducción de lib/meta.js.
use crate::xml::Registro;
use serde_json::{json, Map, Value};

const GENEROS: &[(&[&str], &str)] = &[
    (&["fight"], "Pelea"),
    (&["platform"], "Plataformas"),
    (&["shooter"], "Disparos"),
    (&["sports"], "Deportes"),
    (&["puzzle"], "Puzle"),
    (&["maze"], "Laberinto"),
    (&["driving", "racing"], "Carreras"),
    (&["action"], "Acción"),
    (&["adventure"], "Aventura"),
    (&["beat 'em up"], "Beat 'em up"),
    (&["board game"], "Juego de mesa"),
    (&["casino"], "Casino"),
    (&["compilation"], "Compilación"),
    (&["construction"], "Construcción y gestión"),
    (&["education"], "Educativo"),
    (&["flight"], "Simulador de vuelo"),
    (&["horror"], "Terror"),
    (&["life simulation"], "Simulación de vida"),
    (&["mmo"], "MMO"),
    (&["music"], "Música"),
    (&["party"], "Fiesta"),
    (&["pinball"], "Pinball"),
    (&["quiz"], "Preguntas"),
    (&["role-playing", "rpg"], "RPG"),
    (&["sandbox"], "Mundo abierto"),
    (&["stealth"], "Sigilo"),
    (&["strategy"], "Estrategia"),
    (&["vehicle"], "Simulación de vehículos"),
    (&["visual novel"], "Novela visual"),
];

fn genero(g: &str) -> String {
    let min = g.to_lowercase();
    for (prefijos, es) in GENEROS {
        if prefijos.iter().any(|p| min.starts_with(p)) { return (*es).to_string(); }
    }
    g.to_string()
}

fn modo(m: &str) -> String {
    let s = m.to_lowercase();
    if s.contains("coop") { return "Cooperativo".into(); }
    if s == "single player" || s == "un jugador" { return "Un jugador".into(); }
    if s.contains("multi") || tiene_n_player(&s) { return "Multijugador".into(); }
    m.to_string()
}

/// `/\d-player/`
fn tiene_n_player(s: &str) -> bool {
    let b = s.as_bytes();
    s.match_indices("-player").any(|(i, _)| i > 0 && b[i - 1].is_ascii_digit())
}

pub fn etiqueta_categoria(c: &str) -> String {
    match c {
        "Consoles" => "Consolas", "Handhelds" => "Portátiles", "Arcade" => "Arcade", "Computers" => "Computadoras",
        otro => return otro.to_string(),
    }.to_string()
}

// Año de lanzamiento y generación de consola (0 = sin generación: arcade y computadoras).
const PLATAFORMAS: &[(&str, i64, u8)] = &[
    ("Atari 2600", 1977, 2), ("ColecoVision", 1982, 2), ("Mattel Intellivision", 1979, 2),
    ("Nintendo Entertainment System", 1983, 3), ("Sega Master System", 1985, 3),
    ("NEC TurboGrafx-16", 1987, 4), ("NEC TurboGrafx-CD", 1988, 4), ("PC Engine SuperGrafx", 1989, 4),
    ("Sega Genesis", 1988, 4), ("Sega CD", 1991, 4), ("Sega 32X", 1994, 4),
    ("Super Nintendo Entertainment System", 1990, 4), ("Nintendo Game Boy", 1989, 4), ("Sega Game Gear", 1990, 4),
    ("Sony Playstation", 1994, 5), ("Sega Saturn", 1994, 5), ("Nintendo 64", 1996, 5),
    ("Nintendo Virtual Boy", 1995, 5), ("Nintendo Game Boy Color", 1998, 5), ("SNK Neo Geo Pocket Color", 1999, 5),
    ("WonderSwan Color", 2000, 6),
    ("Sega Dreamcast", 1998, 6), ("Sony Playstation 2", 2000, 6), ("Nintendo GameCube", 2001, 6),
    ("Microsoft Xbox", 2001, 6), ("Nintendo Game Boy Advance", 2001, 6),
    ("Microsoft Xbox 360", 2005, 7), ("Sony Playstation 3", 2006, 7), ("Nintendo Wii", 2006, 7),
    ("Nintendo DS", 2004, 7), ("Sony PSP", 2004, 7),
    ("Nintendo 3DS", 2011, 8), ("Nintendo Wii U", 2012, 8), ("Sony Playstation 4", 2013, 8), ("Nintendo Switch", 2017, 8),
    ("Arcade 80's", 1980, 0), ("Arcade 90's", 1990, 0), ("Arcade Y2K", 2000, 0),
    ("Daphne", 1983, 0), ("Sega Naomi", 1998, 0), ("Teknoparrot", 2005, 0),
    ("Microsoft MSX", 1983, 0), ("Sharp X68000", 1987, 0), ("MS-DOS", 1981, 0),
    ("ScummVM", 1987, 0), ("Windows", 1995, 0),
];

/// Plataformas que no están en la tabla: año de la fecha de LaunchBox y, para consolas y portátiles, la
/// generación aproximada por ese año.
const GEN_POR_ANIO: [(i64, i64); 9] = [(1976, 1), (1983, 2), (1987, 3), (1993, 4), (1998, 5), (2005, 6), (2012, 7), (2020, 8), (9999, 9)];

fn cuatro_digitos(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() >= 4 && b[..4].iter().all(u8::is_ascii_digit) { s[..4].parse().ok() } else { None }
}

/// (año, generación); la generación es `None` donde Node daba `null`.
pub fn info_plataforma(nombre: &str, fecha: &str, categoria: &str) -> (Option<i64>, Option<i64>) {
    if let Some((_, anio, gen)) = PLATAFORMAS.iter().find(|(n, _, _)| *n == nombre) {
        return (Some(*anio), if *gen == 0 { None } else { Some(*gen as i64) });
    }
    let anio = cuatro_digitos(fecha);
    let gen = match anio {
        Some(a) if a != 0 && (categoria == "Consoles" || categoria == "Handhelds") => {
            GEN_POR_ANIO.iter().find(|(y, _)| a < *y).map(|(_, g)| *g)
        }
        _ => None,
    };
    (anio, gen)
}

/// `parseFloat` de JavaScript: toma el número que haya al principio del texto; si no hay, NaN.
pub fn parse_float(s: &str) -> f64 {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') { i += 1; }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let ini_dig = i;
    while i < b.len() && b[i].is_ascii_digit() { i += 1; }
    let mut hay = i > ini_dig;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() { j += 1; }
        if j > i + 1 || hay { hay = hay || j > i + 1; i = j; }
    }
    if !hay { return f64::NAN; }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') { j += 1; }
        let ini_exp = j;
        while j < b.len() && b[j].is_ascii_digit() { j += 1; }
        if j > ini_exp { i = j; }
    }
    t[..i].parse::<f64>().unwrap_or(f64::NAN)
}

/// `num()` de meta.js: el número, o 0 si no es un número finito.
pub fn num(v: Option<&String>) -> f64 {
    let n = v.map(|s| parse_float(s)).unwrap_or(f64::NAN);
    if n.is_finite() { n } else { 0.0 }
}

/// Un número como lo escribiría `JSON.stringify`: entero si no tiene decimales.
pub fn num_json(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.007199254740992e15 { json!(n as i64) } else { json!(n) }
}

fn lista(v: Option<&String>, f: impl Fn(&str) -> String) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in v.map(String::as_str).unwrap_or("").split(';') {
        let s = s.trim();
        if s.is_empty() { continue; }
        let m = f(s);
        if !out.contains(&m) { out.push(m); }
    }
    out
}

fn vacio(v: Option<&String>) -> Option<&str> { v.map(String::as_str).filter(|s| !s.is_empty()) }
fn cortar(s: &str, n: usize) -> String { s.chars().take(n).collect() }

#[derive(Clone, Debug)]
pub struct AppExtra { pub id: String, pub nombre: String }

#[derive(Clone, Debug)]
pub struct Juego {
    pub id: String,
    pub titulo: String,
    pub titulo_orden: String,
    pub plataforma: Option<String>,
    pub anio: Option<i64>,
    pub fecha: String,
    pub generos: Vec<String>,
    pub desarrolladora: String,
    pub editora: String,
    pub max_jugadores: Option<f64>,
    pub modos: Vec<String>,
    pub simultaneo: bool,
    pub alternado: bool,
    pub region: String,
    pub comunidad: Option<f64>,
    pub votos: f64,
    pub estrellas: Option<f64>,
    pub esrb: String,
    pub notas: String,
    pub serie: String,
    pub series: Vec<String>,
    pub veces: f64,
    pub tiempo: f64,
    pub ultima: String,
    pub favorito: bool,
    pub completado: bool,
    pub versiones: usize,
    pub video: String,
    pub musica: String,
    pub manual: String,
    pub ruta_app: String,
    pub emulador: String,
    pub linea: String,
    pub carpeta_raiz: String,
    pub apps: Vec<AppExtra>,
}

impl Juego {
    /// `normalizeGame` de meta.js. `None` si el registro no trae ID.
    pub fn normalizar(g: &Registro) -> Option<Juego> {
        let id = g.get("ID")?.clone();
        let fecha_completa = g.get("ReleaseDate").cloned().unwrap_or_default();
        let titulo = vacio(g.get("Title")).unwrap_or("(sin título)").to_string();
        let orden = vacio(g.get("SortTitle")).or(vacio(g.get("Title"))).unwrap_or("").to_lowercase();
        let comunidad_n = num(g.get("CommunityStarRating"));
        let estrellas = {
            let a = num(g.get("StarRatingFloat"));
            if a != 0.0 { Some(a) } else { Some(num(g.get("StarRating"))).filter(|x| *x != 0.0) }
        };
        let modo_txt = g.get("PlayMode").cloned().unwrap_or_default();
        let modo_min = modo_txt.to_lowercase();
        let serie = g.get("Series").cloned().unwrap_or_default();
        let favorito = g.get("Favorite").map(String::as_str) == Some("true");
        let max = num(g.get("MaxPlayers"));
        Some(Juego {
            id,
            titulo,
            titulo_orden: orden,
            plataforma: g.get("Platform").cloned(),
            anio: cuatro_digitos(&fecha_completa),
            fecha: cortar(&fecha_completa, 10),
            generos: lista(g.get("Genre"), genero),
            desarrolladora: g.get("Developer").cloned().unwrap_or_default(),
            editora: g.get("Publisher").cloned().unwrap_or_default(),
            max_jugadores: if max != 0.0 { Some(max) } else { None },
            modos: lista(g.get("PlayMode"), modo),
            simultaneo: modo_min.contains("simultaneous") || modo_min.contains("simult"),
            alternado: modo_min.contains("alternating") || modo_min.contains("turnos"),
            region: g.get("Region").cloned().unwrap_or_default(),
            comunidad: if comunidad_n != 0.0 { Some((comunidad_n * 10.0 + 0.5).floor() / 10.0) } else { None },
            votos: num(g.get("CommunityStarRatingTotalVotes")),
            estrellas,
            esrb: g.get("Rating").cloned().unwrap_or_default(),
            notas: g.get("Notes").map(|s| s.trim().to_string()).unwrap_or_default(),
            series: serie.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
            serie,
            veces: num(g.get("PlayCount")),
            tiempo: num(g.get("PlayTime")),
            ultima: cortar(g.get("LastPlayedDate").map(String::as_str).unwrap_or(""), 10),
            favorito,
            completado: g.get("Completed").map(String::as_str) == Some("true"),
            versiones: 0,
            video: g.get("VideoPath").cloned().unwrap_or_default(),
            musica: g.get("MusicPath").cloned().unwrap_or_default(),
            manual: g.get("ManualPath").cloned().unwrap_or_default(),
            ruta_app: g.get("ApplicationPath").cloned().unwrap_or_default(),
            emulador: g.get("Emulator").cloned().unwrap_or_default(),
            linea: g.get("CommandLine").cloned().unwrap_or_default(),
            carpeta_raiz: g.get("RootFolder").cloned().unwrap_or_default(),
            apps: Vec::new(),
        })
    }

    /// Lo que ve la interfaz (`publicGame` sin medios): los campos de Node, en su mismo orden, sin las
    /// rutas internas. `favorito`, las partidas y la última fecha ya vienen combinados con los datos propios.
    pub fn a_json(&self, favorito: Value, veces: f64, tiempo: f64, ultima: &str) -> Map<String, Value> {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("title".into(), json!(self.titulo));
        o.insert("sortTitle".into(), json!(self.titulo_orden));
        if let Some(p) = &self.plataforma { o.insert("platform".into(), json!(p)); }
        o.insert("year".into(), self.anio.map(|a| json!(a)).unwrap_or(Value::Null));
        o.insert("date".into(), json!(self.fecha));
        o.insert("genres".into(), json!(self.generos));
        o.insert("developer".into(), json!(self.desarrolladora));
        o.insert("publisher".into(), json!(self.editora));
        o.insert("maxPlayers".into(), self.max_jugadores.map(num_json).unwrap_or(Value::Null));
        o.insert("modes".into(), json!(self.modos));
        o.insert("region".into(), json!(self.region));
        o.insert("community".into(), self.comunidad.map(num_json).unwrap_or(Value::Null));
        o.insert("votes".into(), num_json(self.votos));
        o.insert("stars".into(), self.estrellas.map(num_json).unwrap_or(Value::Null));
        o.insert("esrb".into(), json!(self.esrb));
        o.insert("notes".into(), json!(self.notas));
        o.insert("series".into(), json!(self.serie));
        o.insert("seriesList".into(), json!(self.series));
        o.insert("playCount".into(), num_json(veces));
        o.insert("playTime".into(), num_json(tiempo));
        o.insert("lastPlayed".into(), json!(ultima));
        o.insert("favorite".into(), favorito);
        o.insert("completed".into(), json!(self.completado));
        o.insert("versions".into(), json!(self.versiones));
        o.insert("apps".into(), Value::Array(self.apps.iter().map(|a| json!({ "id": a.id, "name": a.nombre })).collect()));
        o
    }
}

/// Modos de juego del inicio (`PLAY_MODES`): id, etiqueta, descripción y la prueba que lo decide.
pub struct ModoJuego { pub id: &'static str, pub etiqueta: &'static str, pub desc: &'static str, pub prueba: fn(&Juego) -> bool }

fn tiene(g: &Juego, m: &str) -> bool { g.modos.iter().any(|x| x == m) }

pub const MODOS_DE_JUEGO: [ModoJuego; 6] = [
    ModoJuego { id: "solo", etiqueta: "Un jugador", desc: "Juegos para jugar solo.",
        prueba: |g| tiene(g, "Un jugador") || (g.max_jugadores == Some(1.0) && !tiene(g, "Multijugador")) },
    ModoJuego { id: "multi", etiqueta: "Multijugador", desc: "Cualquier juego para dos o más personas.",
        prueba: |g| tiene(g, "Multijugador") || g.max_jugadores.map(|m| m > 1.0).unwrap_or(false) || g.simultaneo || g.alternado },
    ModoJuego { id: "coop", etiqueta: "Cooperativo", desc: "Juegan en el mismo equipo.", prueba: |g| tiene(g, "Cooperativo") },
    ModoJuego { id: "p2", etiqueta: "2 jugadores", desc: "Para dos jugadores.", prueba: |g| g.max_jugadores == Some(2.0) },
    ModoJuego { id: "p34", etiqueta: "3 o 4 jugadores", desc: "Para tres o cuatro jugadores.",
        prueba: |g| g.max_jugadores.map(|m| (3.0..=4.0).contains(&m)).unwrap_or(false) },
    ModoJuego { id: "p5", etiqueta: "5 o más", desc: "Para cinco jugadores o más.", prueba: |g| g.max_jugadores.map(|m| m >= 5.0).unwrap_or(false) },
];

#[cfg(test)]
mod pruebas {
    use super::*;

    fn reg(pares: &[(&str, &str)]) -> Registro { pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }

    #[test]
    fn modos_de_juego() {
        let g = Juego::normalizar(&reg(&[("ID", "1"), ("Title", "X"), ("Platform", "P"), ("PlayMode", "Un Jugador; Multijugador; Cooperativo"), ("MaxPlayers", "2")])).unwrap();
        let ids: Vec<_> = MODOS_DE_JUEGO.iter().filter(|m| (m.prueba)(&g)).map(|m| m.id).collect();
        assert_eq!(ids, ["solo", "multi", "coop", "p2"]);
        // Marcado multijugador con dato de 1 jugador: no cuenta como «Un jugador».
        let h = Juego::normalizar(&reg(&[("ID", "2"), ("Title", "Y"), ("Platform", "P"), ("PlayMode", "Multijugador"), ("MaxPlayers", "1")])).unwrap();
        assert!(!(MODOS_DE_JUEGO[0].prueba)(&h));
    }

    #[test]
    fn parse_float_como_js() {
        assert_eq!(parse_float("4.5abc"), 4.5);
        assert_eq!(parse_float("  -3"), -3.0);
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("1e3x"), 1000.0);
        assert_eq!(parse_float("5."), 5.0);
        assert!(parse_float("abc").is_nan());
        assert!(parse_float("").is_nan());
        assert!(parse_float(".").is_nan());
    }

    #[test]
    fn generos_modos_y_plataformas() {
        assert_eq!(genero("Fighting"), "Pelea");
        assert_eq!(genero("Role-Playing"), "RPG");
        assert_eq!(genero("Algo raro"), "Algo raro");
        assert_eq!(modo("Cooperative"), "Cooperativo");
        assert_eq!(modo("Co-op"), "Co-op");
        assert_eq!(modo("4-Player"), "Multijugador");
        assert_eq!(modo("Single Player"), "Un jugador");
        assert_eq!(info_plataforma("Nintendo 64", "", ""), (Some(1996), Some(5)));
        assert_eq!(info_plataforma("Windows", "", ""), (Some(1995), None));
        assert_eq!(info_plataforma("Otra", "1999-01-01T00:00:00", "Consoles"), (Some(1999), Some(6)));
        assert_eq!(info_plataforma("Otra", "1999-01-01", "Arcade"), (Some(1999), None));
    }
}
