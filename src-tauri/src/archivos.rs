// Servir archivos del disco (la interfaz, los medios de LaunchBox, los logos y las marcas), con soporte de
// `Range` para videos y música. Hace lo mismo que `sendFile` de server.js: mismos tipos, mismos encabezados.
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

fn tipo(ext: &str) -> &'static str {
    match ext {
        ".html" => "text/html; charset=utf-8", ".js" | ".mjs" => "text/javascript; charset=utf-8", ".css" => "text/css; charset=utf-8",
        ".json" => "application/json", ".woff2" => "font/woff2", ".svg" => "image/svg+xml",
        ".png" => "image/png", ".jpg" | ".jpeg" => "image/jpeg", ".webp" => "image/webp", ".gif" => "image/gif", ".bmp" => "image/bmp",
        ".mp4" | ".m4v" => "video/mp4", ".webm" => "video/webm", ".mkv" => "video/x-matroska", ".mov" => "video/quicktime",
        ".mp3" => "audio/mpeg", ".ogg" | ".opus" => "audio/ogg", ".wav" => "audio/wav", ".flac" => "audio/flac", ".m4a" => "audio/mp4",
        ".pdf" => "application/pdf", ".txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// `path.extname(file).toLowerCase()`
fn extension(ruta: &Path) -> String {
    let n = ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match n.rfind('.') { Some(i) if i > 0 => n[i..].to_lowercase(), _ => String::new() }
}

/// `raiz` + `rel` sin poder salirse de `raiz`. Error 403 si intenta salir; 404 si trae un nombre imposible.
/// (Con `C:/…` Node daba 403 porque la ruta resultante quedaba fuera de LaunchBox; aquí igual.)
fn unir_seguro(raiz: &Path, rel: &str) -> Result<PathBuf, StatusCode> {
    let mut pila: Vec<&str> = Vec::new();
    for t in rel.split(['/', '\\']) {
        match t {
            "" | "." => {}
            ".." => { if pila.pop().is_none() { return Err(StatusCode::FORBIDDEN); } }
            _ => {
                if t.contains(':') {
                    // Una unidad («C:») como primer tramo se sale de la carpeta; otro «:» es un nombre imposible.
                    let unidad = pila.is_empty() && t.len() == 2 && t.as_bytes()[0].is_ascii_alphabetic();
                    return Err(if unidad { StatusCode::FORBIDDEN } else { StatusCode::NOT_FOUND });
                }
                pila.push(t);
            }
        }
    }
    let mut p = raiz.to_path_buf();
    for t in pila { p.push(t); }
    Ok(p)
}

fn vacia(codigo: StatusCode) -> Response { codigo.into_response() }

pub async fn servir(metodo: &Method, cabeceras: &HeaderMap, raiz: &Path, rel: &str, con_cache: bool) -> Response {
    let ruta = match unir_seguro(raiz, rel) { Ok(r) => r, Err(c) => return vacia(c) };
    let Ok(meta) = tokio::fs::metadata(&ruta).await else { return vacia(StatusCode::NOT_FOUND) };
    if !meta.is_file() { return vacia(StatusCode::NOT_FOUND); }
    let tam = meta.len();
    let base = |codigo: StatusCode| {
        Response::builder().status(codigo)
            .header(header::CONTENT_TYPE, tipo(&extension(&ruta)))
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CACHE_CONTROL, if con_cache { "public, max-age=86400" } else { "no-cache" })
    };
    let (codigo, inicio, fin) = match cabeceras.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(rango) {
        Some((a, b)) => {
            // `bytes=a-b`, `bytes=a-` o `bytes=-n` (los últimos n bytes).
            let ini = match a { Some(x) => x as i128, None => tam as i128 - b.unwrap_or(0) as i128 };
            let fin = match (a, b) { (Some(_), Some(f)) => f as i128, _ => tam as i128 - 1 };
            if ini >= tam as i128 || ini < 0 || fin < ini {
                return Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{tam}")).body(Body::empty()).unwrap_or_default();
            }
            (StatusCode::PARTIAL_CONTENT, ini as u64, (fin.min(tam as i128 - 1)) as u64)
        }
        None => (StatusCode::OK, 0, tam.saturating_sub(1)),
    };
    let largo = if tam == 0 { 0 } else { fin - inicio + 1 };
    let mut r = base(codigo).header(header::CONTENT_LENGTH, largo);
    if codigo == StatusCode::PARTIAL_CONTENT { r = r.header(header::CONTENT_RANGE, format!("bytes {inicio}-{fin}/{tam}")); }
    if *metodo == Method::HEAD || largo == 0 { return r.body(Body::empty()).unwrap_or_default(); }
    let Ok(mut f) = tokio::fs::File::open(&ruta).await else { return vacia(StatusCode::NOT_FOUND) };
    if inicio > 0 && f.seek(SeekFrom::Start(inicio)).await.is_err() { return vacia(StatusCode::INTERNAL_SERVER_ERROR); }
    r.body(Body::from_stream(ReaderStream::new(f.take(largo)))).unwrap_or_default()
}

/// `decodeURIComponent` de JavaScript: falla si un `%` no lleva dos dígitos hexadecimales o el resultado no es UTF-8.
pub fn decodificar_estricto(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3)?;
            if !h.iter().all(u8::is_ascii_hexdigit) { return None; }
            out.push(u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `/bytes=(\d*)-(\d*)/`: (inicio, fin), cada uno opcional.
fn rango(v: &str) -> Option<(Option<u64>, Option<u64>)> {
    let i = v.find("bytes=")? + 6;
    let resto = &v[i..];
    let n1 = resto.bytes().take_while(u8::is_ascii_digit).count();
    let despues = &resto[n1..];
    if !despues.starts_with('-') { return None; }
    let d = &despues[1..];
    let n2 = d.bytes().take_while(u8::is_ascii_digit).count();
    let num = |s: &str| if s.is_empty() { None } else { s.parse().ok() };
    Some((num(&resto[..n1]), num(&d[..n2])))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn rangos() {
        assert_eq!(rango("bytes=0-99"), Some((Some(0), Some(99))));
        assert_eq!(rango("bytes=100-"), Some((Some(100), None)));
        assert_eq!(rango("bytes=-50"), Some((None, Some(50))));
        assert_eq!(rango("bytes=-"), Some((None, None)));
        assert_eq!(rango("algo"), None);
    }

    #[test]
    fn rutas_seguras() {
        let r = Path::new("D:\\x");
        assert!(unir_seguro(r, "a/b.png").is_ok());
        assert!(unir_seguro(r, "a/../b").is_ok());
        assert_eq!(unir_seguro(r, "../b"), Err(StatusCode::FORBIDDEN));
        assert_eq!(unir_seguro(r, "a/..\\..\\b"), Err(StatusCode::FORBIDDEN));
        assert_eq!(unir_seguro(r, "C:/Windows/x"), Err(StatusCode::FORBIDDEN));
        assert_eq!(unir_seguro(r, "a/b:c"), Err(StatusCode::NOT_FOUND));
    }

    #[test]
    fn decodificar() {
        assert_eq!(decodificar_estricto("a%20b%C3%B1"), Some("a bñ".into()));
        assert_eq!(decodificar_estricto("%ZZ"), None);
        assert_eq!(decodificar_estricto("100%"), None);
        assert_eq!(decodificar_estricto("%C3"), None);
        assert_eq!(decodificar_estricto("sin nada"), Some("sin nada".into()));
    }

    #[test]
    fn extensiones() {
        assert_eq!(extension(Path::new("a/B.PNG")), ".png");
        assert_eq!(extension(Path::new("a/.oculto")), "");
        assert_eq!(extension(Path::new("a/sin")), "");
    }
}
