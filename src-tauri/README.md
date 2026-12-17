# Pandora's Box en Rust (Tauri 2)

Versión en Rust de Pandora. La interfaz es la misma (`../public`, los 31 temas); lo que cambia es el programa:
Electron y Node se reemplazan por Tauri 2 y un servidor local en Rust con las mismas rutas que `server.js`.
Está en construcción en la rama `rust`; la versión que se usa sigue siendo la de Electron (`main`).

## Compilar

Requisitos: Windows 10/11 con WebView2 (Windows 11 ya lo trae) y Rust estable (`rustup`).

```
cd src-tauri
cargo build            # depuración: target/debug/pandora.exe (con consola)
cargo build --release  # target/release/pandora.exe (~7 MB)
```

En desarrollo, el programa toma `public/` y `datos/` de la raíz del repositorio. Instalado, los busca junto al `.exe`.

Variables de entorno:

| Variable | Para qué |
|---|---|
| `PANDORA_DATA` | Otra carpeta de datos (para probar sin tocar la tuya) |
| `LB_PATH` | Carpeta de LaunchBox, sin pasar por la bienvenida |
| `PANDORA_DEPURAR=<puerto>` | Abre el puerto de diagnóstico de WebView2 (DevTools/CDP) para pruebas y capturas |
| `PANDORA_SIN_VENTANA=1` | Solo el servidor, sin ventana (para el comparador y las pruebas) |

## Mapa del código

| Archivo | Qué hace | Equivale a |
|---|---|---|
| `src/main.rs` | Ventana a pantalla completa, instancia única, sonido sin clic, avisos de foco, comandos del puente | `main.js` |
| `src/puente.js` | `window.pandora` para la interfaz (sobre el IPC de Tauri) y errores de pantalla al registro | `preload.js` |
| `src/servidor.rs` | Estado, rutas de la API (axum), guardia de los POST, calentamiento en segundo plano | `server.js` |
| `src/biblioteca.rs` | Lee LaunchBox, arma plataformas, modos, géneros, desarrolladoras y series; respuestas de `/api/library`, `games`, `random` | `loadLibrary`, `publicGame`, `api` |
| `src/medios.rs` | Índice de imágenes, videos, música y manuales por plataforma; emparejamiento por título | «Índice de medios» de `server.js` |
| `src/meta.rs` | Géneros y modos en español, generaciones, juego normalizado | `lib/meta.js` |
| `src/xml.rs` | Lector de los XML planos de LaunchBox | `records`, `decode` |
| `src/orden.rs` | Orden de textos igual a `localeCompare(…, 'es')` (ICU4X) | |
| `src/archivos.rs` | Archivos con `Range`, tipos y rutas seguras | `sendFile` |
| `src/logos.rs` | Solo `url()` de los logos de desarrolladoras (la búsqueda llega en la etapa 6) | `lib/logos.js` |
| `src/datos.rs` | Rutas, lectura y escritura de `datos/`, registro, búsqueda de LaunchBox | partes de `server.js` |
| `build.rs` + `capabilities/` | Declaran los comandos del puente y les dan permiso desde `http://127.0.0.1` | |
| `pruebas/comparar.js` | Compara las respuestas de Node y de Rust con la misma biblioteca (ver abajo) | |
| `pruebas/cdp.js` | Evalúa JavaScript en la ventana por CDP: `node cdp.js <puerto> "<expresión>"` | |
| `pruebas/ventana.ps1` | Minimiza (6) o restaura (9) la ventana de Pandora | |

## Probar contra Node (comparador)

Con la misma carpeta de LaunchBox y **copias** de `datos` (la API escribe ahí):

```
# Node (desde la raíz del repositorio)
set PANDORA_DATA=<copia-node> & set LB_PATH=<LaunchBox> & set PORT=7801 & node server.js
# Rust
set PANDORA_SIN_VENTANA=1 & set PANDORA_DATA=<copia-rust> & set LB_PATH=<LaunchBox> & src-tauri\target\release\pandora.exe
# Comparar (el puerto de Rust sale en su consola)
node src-tauri/pruebas/comparar.js http://127.0.0.1:7801 http://127.0.0.1:<puerto> --escribir=<copia-node>,<copia-rust>
```
Compara todas las respuestas JSON (biblioteca, cada plataforma y colección, todos los juegos con sus medios), los archivos con
`Range`, los intentos de salirse de la carpeta y, con `--escribir`, las rutas que cambian datos y los archivos que dejan.
Pon `"devLogos": false` en el `ajustes.json` de las dos copias para que Node no busque logos en internet.

## Decisiones

- **El servidor HTTP se queda** para que `public/` sea idéntico en las dos versiones durante la mudanza.
- **Datos compatibles:** mismos archivos y formato en `datos/` (ajustes, favoritos, estadísticas, registro).
- La interfaz se sirve desde `http://127.0.0.1:<puerto>`; por eso los comandos del puente se declaran en `build.rs`
  y se permiten en `capabilities/default.json` (sección `remote`).
- `public/app.js` envuelve `fetch` para poner `X-Pandora` en los POST. Antes copiaba los encabezados con `...`, lo que
  borraba los de un objeto `Headers` (el IPC de Tauri usa uno); ahora usa `new Headers()`. En Electron no cambia nada.

- **El orden en español** usa ICU4X (`icu_collator`) con los datos de CLDR, los mismos que `localeCompare` de V8. Cada lista se ordena
  por un rango calculado una vez para todos los títulos. Suma ~1.4 MB al `.exe`.
- **Resumen de plataformas:** `datos/cache-plataformas.json` tiene el mismo formato que el de Node (se pueden compartir). Al elegir otra
  carpeta de LaunchBox Rust lo descarta; Node lo dejaba viejo hasta el siguiente refresco.

## Límites conocidos

- `/api/launch`, `/api/close` y `/api/status` aún no hacen nada (etapa 5).
- `/api/recomendados` y `recs` de `/api/library` salen vacíos (etapa 6); el comparador ignora `recs`.
- Buscar, quitar o reintentar logos de desarrolladoras (`/api/devlogo`, `?retry=1`) llega en la etapa 6; ya se muestran los que existen.
- El actualizador es de la etapa 7.

## Estado

Etapa 4 de 7: biblioteca y API. Con la biblioteca real (5,800 juegos, 43 plataformas) las respuestas de Rust son idénticas a las
de Node (2,448 pruebas del comparador). Falta el lanzador y el control (etapa 5), recomendados y logos (6) y el actualizador (7).
El plan completo está en las notas del proyecto, fuera del repositorio.
