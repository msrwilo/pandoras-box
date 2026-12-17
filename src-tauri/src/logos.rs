// Logos de las desarrolladoras. Etapa 4: solo saber cuál archivo hay para cada una (`url`), porque la
// biblioteca lo necesita. Buscarlos en Wikidata y Wikipedia, quitarlos y pedirlos de nuevo llega en la etapa 6.
use crate::medios::codificar;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const EXT: [&str; 5] = [".png", ".svg", ".webp", ".jpg", ".jpeg"];

pub struct Logos {
    pub dir: PathBuf,
    /// nombre -> archivo (o `None` si ya se buscó sin éxito)
    conocidos: Mutex<HashMap<String, Option<String>>>,
}

/// Nombre de archivo de una empresa: sin `\ / : * ? " < > |`.
pub fn seguro(nombre: &str) -> String {
    nombre.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>().trim().to_string()
}

impl Logos {
    pub fn nuevo(datos: &Path) -> Self {
        Logos { dir: datos.join("logos").join("desarrolladoras"), conocidos: Mutex::new(HashMap::new()) }
    }

    /// `Some(Some(archivo))` si hay logo, `Some(None)` si ya se buscó y no hay, `None` si aún no se ha buscado.
    fn buscar(&self, nombre: &str) -> Option<Option<String>> {
        let mut c = self.conocidos.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = c.get(nombre) { return Some(v.clone()); }
        let base = self.dir.join(seguro(nombre));
        let base = base.to_string_lossy().into_owned();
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

    /// De dónde salió el logo (el registro `origen.json` que escribe el buscador); `Null` si lo puso una persona.
    pub fn origen(&self, nombre: &str) -> serde_json::Value {
        crate::datos::leer_json(&self.dir.join("origen.json")).and_then(|m| m.get(nombre).cloned()).unwrap_or(serde_json::Value::Null)
    }

    /// Olvida lo que sabía (al borrar los logos desde Ajustes).
    pub fn olvidar(&self) { self.conocidos.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
}
