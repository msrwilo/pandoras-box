// Pandora.exe (versión en Rust): abre la interfaz a pantalla completa con el servidor por dentro.
// Hace lo que hacía main.js en Electron.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archivos;
mod biblioteca;
mod datos;
mod lanzador;
mod logos;
mod medios;
mod meta;
mod orden;
mod recomendar;
mod servidor;
mod ventanas;
mod xml;

use serde_json::{json, Value};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const PUENTE: &str = include_str!("puente.js");
// Sonido sin clic y sin frenar la interfaz en segundo plano. Las tres primeras son las que Tauri pone
// por defecto; al dar argumentos propios hay que repetirlas.
const ARGS_NAVEGADOR: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --autoplay-policy=no-user-gesture-required --disable-renderer-backgrounding \
    --disable-background-timer-throttling";

/// Con `PANDORA_DEPURAR=<puerto>` se abre el puerto de diagnóstico de WebView2 (pruebas y capturas).
fn args_navegador() -> String {
    match std::env::var("PANDORA_DEPURAR") {
        Ok(p) if p.parse::<u16>().is_ok() => format!("{ARGS_NAVEGADOR} --remote-debugging-port={p}"),
        _ => ARGS_NAVEGADOR.to_string(),
    }
}

fn mostrar(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_fullscreen(true);
        let _ = w.set_focus();
    }
}

/// Al terminar un juego: Pandora vuelve al frente. Si Windows no la deja (bloqueo de primer plano),
/// se usa el mismo truco con que el lanzador pone el juego al frente.
#[cfg(windows)]
fn volver_al_frente(app: &AppHandle, rutas: &datos::Rutas) {
    mostrar(app);
    let Some(w) = app.get_webview_window("main") else { return };
    let Ok(hwnd) = w.hwnd() else { return };
    let h = hwnd.0 as isize;
    let (app, rutas) = (app.clone(), rutas.clone());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let antes = ventanas::al_frente_ahora().0;
        if antes == h { return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = app.run_on_main_thread(move || { let _ = tx.send(ventanas::poner_al_frente(h)); });
        let mut como = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or("sin respuesta");
        if como != "directo" && como != "forzado" { como = ventanas::rescatar(h).unwrap_or(como); }
        datos::registrar(&rutas, &format!("Pandora vuelve al frente ({como}; ventana {h}, al frente estaba {antes})"));
    });
}
#[cfg(not(windows))]
fn volver_al_frente(app: &AppHandle, _rutas: &datos::Rutas) { mostrar(app); }

#[tauri::command]
fn salir(app: AppHandle) { app.exit(0); }

/// Elegir la carpeta de LaunchBox con el explorador de Windows.
#[tauri::command]
async fn elegir_carpeta(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialogo = app.dialog().file().set_title("Elige la carpeta de LaunchBox");
    if let Some(w) = app.get_webview_window("main") { dialogo = dialogo.set_parent(&w); }
    dialogo.pick_folder(move |p| { let _ = tx.send(p); });
    rx.await.ok().flatten()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn version(app: AppHandle) -> Value {
    json!({ "app": app.package_info().version.to_string(), "motor": "rust" })
}

/// El actualizador llega en la etapa 7.
#[tauri::command]
fn buscar_actualizacion() -> Value { json!({ "estado": "apagada" }) }

#[tauri::command]
fn reiniciar_para_actualizar() {}

fn main() {
    // Ayudante para poner una ventana al frente (ver ventanas::rescatar). No pasa por la instancia única ni abre ventana.
    #[cfg(windows)]
    {
        let a: Vec<String> = std::env::args().collect();
        if a.len() == 3 && a[1] == "--al-frente" {
            let ok = a[2].parse::<isize>().map(ventanas::como_alt_tab).unwrap_or(false);
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    let rutas = datos::Rutas::detectar();
    let _ = std::fs::create_dir_all(&rutas.datos);

    tauri::Builder::default()
        // Una sola Pandora: si se abre otra vez, la que ya estaba vuelve al frente.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| mostrar(app)))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![salir, elegir_carpeta, version, buscar_actualizacion, reiniciar_para_actualizar])
        .setup(move |app| {
            let estado = servidor::Estado::nuevo(rutas.clone());
            // Al abrir un juego, Pandora espera a que el juego esté al frente y entonces se hace a un lado;
            // al cerrarlo, regresa al frente.
            let h = app.handle().clone();
            let _ = estado.en_ventana.set(Box::new(move |f| { let _ = h.run_on_main_thread(f); }));
            let h = app.handle().clone();
            let r = rutas.clone();
            let _ = estado.avisos.set(Box::new(move |ev| match ev {
                "game-window" => {
                    if let Some(w) = h.get_webview_window("main") { if !w.is_minimized().unwrap_or(false) { let _ = w.minimize(); } }
                }
                "game-end" => {
                    let (h, r) = (h.clone(), r.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let h2 = h.clone();
                        let _ = h.run_on_main_thread(move || volver_al_frente(&h2, &r));
                    });
                }
                _ => {}
            }));
            let puerto = servidor::arrancar(estado)?;
            datos::registrar(&rutas, &format!("Pandora (Rust) lista en http://127.0.0.1:{puerto}"));
            // Solo para pruebas: PANDORA_SIN_VENTANA=1 deja el servidor funcionando sin abrir la ventana.
            if std::env::var_os("PANDORA_SIN_VENTANA").is_some() { return Ok(()); }
            let url = format!("http://127.0.0.1:{puerto}/").parse()?;
            let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("Pandora’s Box")
                .fullscreen(true)
                .visible(false)
                .background_color(tauri::window::Color(2, 1, 16, 255))
                .data_directory(rutas.datos.join("navegador"))
                .additional_browser_args(&args_navegador())
                .initialization_script(PUENTE)
                .on_page_load(|w, p| { if p.event() == PageLoadEvent::Finished { let _ = w.show(); } })
                .build()?;
            // Avisa a la interfaz cuando deja de estar al frente, para que pause videos y sonido.
            // Como Electron: minimizar = false, restaurar = true, perder o ganar el foco = false o true.
            let h = app.handle().clone();
            let minimizada = std::sync::atomic::AtomicBool::new(false);
            w.on_window_event(move |e| match e {
                WindowEvent::Focused(f) => { let _ = h.emit("front", *f); }
                WindowEvent::Resized(_) => {
                    use std::sync::atomic::Ordering;
                    let ahora = h.get_webview_window("main").and_then(|w| w.is_minimized().ok()).unwrap_or(false);
                    if ahora != minimizada.swap(ahora, Ordering::Relaxed) { let _ = h.emit("front", !ahora); }
                }
                _ => {}
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("No pude iniciar Pandora");
}
