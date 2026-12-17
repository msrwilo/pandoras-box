// XML mínimo de LaunchBox: registros planos `<Game><Campo>valor</Campo>…</Game>`.
// Hace lo mismo que `records()` y `decode()` de server.js (que usaban expresiones regulares):
// no valida el XML, solo saca los campos de cada registro. Solo lectura.
use std::collections::HashMap;

pub type Registro = HashMap<String, String>;

fn es_palabra(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }

/// Equivale a `&(#x[0-9a-f]+|#\d+|\w+);` con reemplazo. Los nombres de entidad distinguen mayúsculas.
pub fn decodificar(s: &str) -> String {
    if !s.contains('&') { return s.to_string(); }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut desde = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(fin) = b[i + 1..].iter().position(|&c| c == b';') {
                let cuerpo = &s[i + 1..i + 1 + fin];
                if let Some(r) = entidad(cuerpo) {
                    out.push_str(&s[desde..i]);
                    out.push_str(&r);
                    i += fin + 2;
                    desde = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[desde..]);
    out
}

fn entidad(e: &str) -> Option<String> {
    let eb = e.as_bytes();
    if eb.is_empty() { return None; }
    if eb[0] == b'#' {
        let cod = if eb.len() > 2 && (eb[1] == b'x' || eb[1] == b'X') && eb[2..].iter().all(u8::is_ascii_hexdigit) {
            u32::from_str_radix(&e[2..], 16).ok()
        } else if eb.len() > 1 && eb[1..].iter().all(u8::is_ascii_digit) {
            e[1..].parse::<u32>().ok()
        } else {
            return None;
        };
        // Un código inválido (por ejemplo, un sustituto suelto) se deja tal cual, como texto.
        return cod.and_then(char::from_u32).map(|c| c.to_string());
    }
    if !eb.iter().all(|&c| es_palabra(c)) { return None; }
    Some(match e {
        "amp" => "&", "lt" => "<", "gt" => ">", "quot" => "\"", "apos" => "'",
        _ => return None,
    }.to_string())
}

/// Todos los registros `<tag>…</tag>` del texto, cada uno con sus campos `<Campo>valor</Campo>`.
/// Si un campo se repite, gana el último, como en Node.
pub fn registros(xml: &str, tag: &str) -> Vec<Registro> {
    let abre = format!("<{tag}>");
    let cierra = format!("</{tag}>");
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = xml[pos..].find(&abre) {
        let ini = pos + i + abre.len();
        let Some(f) = xml[ini..].find(&cierra) else { break };
        out.push(campos(&xml[ini..ini + f]));
        pos = ini + f + cierra.len();
    }
    out
}

/// Equivale a `/<(\w+)>([\s\S]*?)<\/\1>/g` sobre el cuerpo de un registro.
fn campos(cuerpo: &str) -> Registro {
    let mut o = Registro::new();
    let b = cuerpo.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' { i += 1; continue; }
        let mut j = i + 1;
        while j < b.len() && es_palabra(b[j]) { j += 1; }
        if j > i + 1 && j < b.len() && b[j] == b'>' {
            let nombre = &cuerpo[i + 1..j];
            let cierre = format!("</{nombre}>");
            if let Some(f) = cuerpo[j + 1..].find(&cierre) {
                o.insert(nombre.to_string(), decodificar(&cuerpo[j + 1..j + 1 + f]));
                i = j + 1 + f + cierre.len();
                continue;
            }
        }
        i += 1;
    }
    o
}

/// Lee un archivo de texto; si no existe o falla, devuelve vacío (como `readXML`).
pub fn leer(ruta: &std::path::Path) -> String {
    std::fs::read(ruta).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn entidades() {
        assert_eq!(decodificar("Tom &amp; Jerry &lt;3 &#233; &#xE9; &AMP; &raro; &#999999999;"), "Tom & Jerry <3 é é &AMP; &raro; &#999999999;");
        assert_eq!(decodificar("sin nada"), "sin nada");
        assert_eq!(decodificar("&amp;amp;"), "&amp;");
    }

    #[test]
    fn registros_y_campos() {
        let xml = "<?xml?><LaunchBox><Game><ID>1</ID><Title>A &amp; B</Title><Vacio></Vacio><Notes>x\ny</Notes></Game>\
                   <Game><ID>2</ID><ID>3</ID><Otro /></Game></LaunchBox>";
        let r = registros(xml, "Game");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0]["Title"], "A & B");
        assert_eq!(r[0]["Vacio"], "");
        assert_eq!(r[0]["Notes"], "x\ny");
        assert_eq!(r[1]["ID"], "3");
        assert!(!r[1].contains_key("Otro"));
    }
}
