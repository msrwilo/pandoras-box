// Los comandos del puente se declaran aquí para poder darles permiso desde la interfaz,
// que se sirve desde http://127.0.0.1 (capabilities/default.json).
const COMANDOS: &[&str] = &["salir", "elegir_carpeta", "version", "buscar_actualizacion", "reiniciar_para_actualizar"];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMANDOS)),
    )
    .expect("tauri-build");
}
