# Pandora's Box en Rust (Tauri 2)

Versión en Rust de Pandora. La interfaz es la misma (`../public`, los 31 temas); lo que cambia es el programa:
Electron y Node se reemplazan por Tauri 2 y un servidor local en Rust con las mismas rutas que `server.js`.
Está en construcción en la rama `rust`; la versión que se usa sigue siendo la de Electron (`main`).

## Compilar

Requisitos: Windows 10/11 con WebView2 (Windows 11 ya lo trae) y Rust estable (`rustup`).

```
cd src-tauri
cargo build            # depuración: target/debug/pandora.exe (con consola)
cargo build --release  # target/release/pandora.exe (~6 MB)
```

En desarrollo, el programa toma `public/` y `datos/` de la raíz del repositorio. Instalado, los busca junto al `.exe`.

Variables de entorno:

| Variable | Para qué |
|---|---|
| `PANDORA_DATA` | Otra carpeta de datos (para probar sin tocar la tuya) |
| `LB_PATH` | Carpeta de LaunchBox, sin pasar por la bienvenida |
| `PANDORA_DEPURAR=<puerto>` | Abre el puerto de diagnóstico de WebView2 (DevTools/CDP) para pruebas y capturas |

## Mapa del código

| Archivo | Qué hace | Equivale a |
|---|---|---|
| `src/main.rs` | Ventana a pantalla completa, instancia única, sonido sin clic, avisos de foco, comandos del puente | `main.js` |
| `src/puente.js` | `window.pandora` para la interfaz (sobre el IPC de Tauri) y errores de pantalla al registro | `preload.js` |
| `src/servidor.rs` | Servidor local en 127.0.0.1 (axum): API, guardia de los POST, archivos con rangos | `server.js` |
| `src/datos.rs` | Rutas, lectura y escritura de `datos/`, registro, búsqueda de LaunchBox | partes de `server.js` |
| `build.rs` + `capabilities/` | Declaran los comandos del puente y les dan permiso desde `http://127.0.0.1` | |
| `pruebas/cdp.js` | Evalúa JavaScript en la ventana por CDP: `node cdp.js <puerto> "<expresión>"` | |
| `pruebas/ventana.ps1` | Minimiza (6) o restaura (9) la ventana de Pandora | |

## Decisiones

- **El servidor HTTP se queda** para que `public/` sea idéntico en las dos versiones durante la mudanza.
- **Datos compatibles:** mismos archivos y formato en `datos/` (ajustes, favoritos, estadísticas, registro).
- La interfaz se sirve desde `http://127.0.0.1:<puerto>`; por eso los comandos del puente se declaran en `build.rs`
  y se permiten en `capabilities/default.json` (sección `remote`).
- `public/app.js` envuelve `fetch` para poner `X-Pandora` en los POST. Antes copiaba los encabezados con `...`, lo que
  borraba los de un objeto `Headers` (el IPC de Tauri usa uno); ahora usa `new Headers()`. En Electron no cambia nada.

## Estado

Etapa 3 de 7: esqueleto. Hay ventana, puente, ajustes, registro, bienvenida, marcas y archivos.
La biblioteca, los juegos, el control, los recomendados, los logos y el actualizador vienen después.
El plan completo está en las notas del proyecto, fuera del repositorio.
