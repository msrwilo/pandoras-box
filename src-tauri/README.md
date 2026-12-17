# Pandora's Box en Rust (Tauri 2)

Versión en Rust de Pandora. La interfaz es la misma (`../public`, los 30 temas); lo que cambia es el programa:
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
| `PANDORA_RAMA=<rama>` | Rama de GitHub que sigue el actualizador (por defecto `main`; para probar con `rust`) |
| `PANDORA_PRERELEASE=1` | El programa se actualiza también desde un *pre-release* (solo pruebas) |
| `PANDORA_RELEASE=<etiqueta>` | En Electron: la mudanza usa ese release en vez del último (solo pruebas) |
| `PANDORA_AHORA=<ms>` | Fija «hoy» para los recomendados (solo para `pruebas/recs.js`) |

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
| `src/logos.rs` | Logos de desarrolladoras: los que ya hay, la búsqueda en segundo plano (Wikidata y Wikipedia, con `ureq`), `origen.json`, quitar (a `logos/papelera`) y buscar de nuevo | `lib/logos.js` |
| `src/actualizar.rs` | Actualización desde GitHub: la pantalla archivo por archivo y el programa desde el release; instala al arrancar, vigila el programa nuevo y regresa al anterior si no arranca | `lib/actualizar.js` y parte de `main.js` |
| `../lib/migrar.js` | (En Electron) baja el `pandora.exe` del release, cambia el programa y regresa a Electron si Rust no arranca | |
| `src/recomendar.rs` | Las ocho filas de recomendados (Porque jugaste, Para ti, Acompañado, 3D, 2D, Joyas, Series, Cortas) con la misma aritmética que JavaScript | `lib/recomendar.js` |
| `src/lanzador.rs` | Arma la línea de comandos como LaunchBox, abre el juego, lo sigue, lo cierra, anota la partida; vigía del control y de la ventana; `/api/launch`, `/api/close`, `/api/status` | `lib/launch.js` |
| `src/ventanas.rs` | Windows: XInput, árbol de procesos (Toolhelp32), ventanas del juego, prioridad, poner al frente | `lib/win.js` |
| `src/datos.rs` | Rutas, lectura y escritura de `datos/`, registro, búsqueda de LaunchBox | partes de `server.js` |
| `build.rs` + `capabilities/` | Declaran los comandos del puente y les dan permiso desde `http://127.0.0.1` | |
| `pruebas/comparar.js` | Compara las respuestas de Node y de Rust con la misma biblioteca (ver abajo) | |
| `pruebas/cdp.js` | Evalúa JavaScript en la ventana por CDP: `node cdp.js <puerto> "<expresión>"` | |
| `pruebas/lineas.js` | Compara la línea de comandos que arman Node y Rust para cada juego y aplicación adicional, sin abrir nada | |
| `pruebas/cdp-modulo.js` | Como `cdp.js` pero evalúa dentro de `app.js` (es un módulo): `node cdp-modulo.js <puerto> 244 "Playing.launch(…)"` | |
| `pruebas/recs.js` | Compara los recomendados de Node y Rust con seis historiales inventados (`PANDORA_AHORA` fija la fecha de hoy) | |
| `pruebas/ahora.js` | Precarga de Node para `recs.js`: le inyecta la fecha fija | |
| `pruebas/logos.js` | Compara la búsqueda de logos de Node y Rust con unos nombres (usa internet) | |
| `pruebas/ventana.ps1` | Minimiza (6) o restaura (9) la ventana de Pandora | |
| `pruebas/temas.js` + `temas.py` | Captura el inicio de los 30 temas en Electron y en Rust con las mismas condiciones y los compara lado a lado | |
| `empaquetar.js` + `LEEME.txt` | Arma el zip portátil y el `pandora.exe` suelto para el release | |

## Actualización automática

- **La pantalla** (`public/` y `docs/GUIA.md`) se actualiza como en Electron: Pandora pregunta a GitHub por el último commit de
  `main`, compara cada archivo con su huella de git, baja solo lo que cambió a `datos/actualizacion/pendiente` y lo instala al
  reiniciar (respaldo en `datos/actualizacion/respaldo`, lo quitado en `datos/actualizacion/papelera`). Al minuto de abrir y cada
  30 minutos; se apaga con `autoUpdate: false` en `ajustes.json`. Nunca reinicia durante un juego.
- **El programa** (`Pandora.exe`) cambia cuando la versión de `src-tauri/Cargo.toml` en GitHub es mayor que la suya: se baja el
  `pandora.exe` del release `v<versión>` (se verifica con el sha256 que da GitHub y que sea un programa de Windows). Si el release aún
  no existe, avisa «descarga el zip». Al instalar, el programa viejo queda como `Pandora.exe.anterior`, abre el nuevo y lo vigila: si
  el nuevo se cierra sin llegar a mostrar la pantalla, regresa al anterior y ese commit queda marcado como fallido. Si el nuevo se
  cuelga antes de mostrarla, la vuelta atrás ocurre al abrirlo la siguiente vez.
- **Seguro:** solo se instala desde un commit que traiga `src-tauri/src/actualizar.rs`. Mientras `main` sea la versión de Electron,
  las instalaciones de Rust no bajan nada de ahí.
- **Electron** no instala `src-tauri/` (excluido en `lib/actualizar.js`). Esa exclusión solo protege a las instalaciones que ya la
  tengan: tiene que llegar a `main` antes que el código de Rust.

## Mudanza automática desde Electron (`lib/migrar.js`)

Quien ya tiene la versión de Electron pasa a la de Rust sin descargar nada a mano:

1. Su Electron baja de `main` el código nuevo como cualquier actualización (incluye `lib/migrar.js`) y se reinicia.
2. Cuando ya no hay archivos que bajar, pregunta por el **último release** (`/releases/latest`; los *pre-release* no cuentan). Si
   trae `pandora.exe`, revisa que la PC tenga WebView2 (si no, se queda en Electron y lo anota una vez), lo baja a
   `datos/actualizacion/rust/` y lo verifica (sha256 de GitHub, tamaño, que sea un programa). Avisa que hay actualización como siempre:
   la interfaz espera a que nadie toque el control y nunca reinicia durante un juego.
3. Al reiniciar, Electron copia `public/` y `docs/GUIA.md` junto al programa, pasa la carpeta de LaunchBox a `datos/config.json` si
   estaba en el `config.json` de la app, renombra su `Pandora.exe` a `Pandora.exe.anterior`, pone el de Rust y lo abre. Se queda
   vigilando sin ventana: si Rust muestra la pantalla, Electron se cierra; si Rust no abre o se cierra antes, Electron se pone de vuelta,
   se abre normal y no vuelve a intentar con esa versión (`rustFallido` en `estado.json`). Si Rust se cuelga, regresa solo a Electron
   la siguiente vez que se abra.
4. En el siguiente arranque de Rust (ya confirmado), los restos de Electron (`resources`, `locales`, DLL y `.pak`, unos 290 MB) van a
   `datos/actualizacion/papelera/electron-<fecha>`, que el usuario puede borrar. `datos/` (favoritos, ajustes, historial) no se toca.

Detalles que importan:
- Mientras Electron vigila, Chromium sigue lanzando procesos auxiliares con la ruta de `Pandora.exe` (`--type=gpu-process`,
  `--type=utility`…), que ahora es Rust. `main.rs` termina de inmediato con cualquier `--type=`; si no, contaban como intento fallido.
- Abrir Pandora otra vez durante la prueba (doble clic) no cuenta como fallo mientras el primer proceso siga vivo
  (`probando.pid` en `estado.json`).
- El actualizador de Electron que ya está instalado (de antes de esto) también baja `src-tauri/` la primera vez; no estorba y se va
  a la papelera con la mudanza.
- Para probar: `PANDORA_RELEASE=v1.7.0` hace que Electron use ese release aunque sea *pre-release*, y `PANDORA_PRERELEASE=1` deja
  que Rust se actualice desde uno.

## Publicar una versión

1. Si cambió el programa (cualquier cosa en `src-tauri/src`), sube la versión en `src-tauri/Cargo.toml` y en `package.json`. Si solo
   cambió `public/`, no hace falta: se actualiza sola.
2. `cargo build --release` y `node src-tauri/empaquetar.js <carpeta>` (con todo en commit).
3. Release `v<versión>` en GitHub con los dos archivos que deja el empaquetador: el zip y `pandora.exe` (con ese nombre).
   Primero como *pre-release* (nadie lo recibe) para probarlo con `PANDORA_RELEASE`; al marcarlo como último release, las
   instalaciones de Electron se mudan solas y las de Rust se actualizan.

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

**Líneas de comandos** (sin abrir juegos): Rust con `PANDORA_EN_SECO=1` hace que `/api/launch` devuelva lo que ejecutaría.
```
set PANDORA_EN_SECO=1 & set PANDORA_SIN_VENTANA=1 & set PANDORA_DATA=<copia-rust> & src-tauri\target\release\pandora.exe
node src-tauri/pruebas/lineas.js <puerto de Rust> <copia-node>
```
Node se levanta dentro del script con el lanzador envuelto, así que tampoco abre nada.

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

- **Volver al frente.** Si al terminar un juego Windows le da el foco a un programa abierto como administrador
  (en Atlas, ThrottleStop), no deja que Pandora lo recupere: ni el truco de Electron (tecla Alt y `AttachThreadInput`)
  ni `SwitchToThisWindow` desde la propia Pandora. Sí lo deja a un proceso recién abierto: Pandora se abre a sí misma con
  `--al-frente <ventana>`, esa copia (sin ventana y sin pasar por la instancia única) hace el cambio como Alt+Tab y termina.
  Se usa igual para poner el juego al frente. El orden es: truco de Electron en el hilo de la ventana → Alt+Tab → ayudante.
- **Diferencias con Electron en el lanzador:** el juego no se mete en un *job object* (en Electron, cerrar Pandora cerraba el juego);
  cuando un emulador se relanza y Pandora sigue a su hijo, ahora nota cuando ese hijo termina (Electron no lo notaba y la partida
  quedaba abierta hasta cerrarla a mano); no hay vigía de PowerShell de respaldo (era para cuando koffi no cargaba; si falta XInput
  se anota en el registro); un `$` en la ruta de una ROM no se interpreta como en `String.replace` de JavaScript.

## Límites conocidos

- Los recomendados cambian con la fecha de hoy; para comparar con Node se fija con `PANDORA_AHORA=<milisegundos>` (solo pruebas).
- La búsqueda de logos usa internet (Wikidata y Wikipedia). Aceptan el alias de una empresa (ITL → Infosys), igual que Node.
  En Node, `research` mientras corre otra búsqueda saca de la cola el nombre equivocado; en Rust no.
- Las capturas de los temas no salen idénticas píxel por píxel: los videos y los dibujos animados se detienen en momentos
  un poco distintos. Ver la comparación en el estado.

## Estado

Versión 1.7.0: las 7 etapas hechas y la mudanza automática desde Electron (`cargo test`: 44 pruebas; `npm test`: 20). La mudanza
se probó con una copia de una instalación real de Electron: el actualizador viejo bajó el código nuevo, Electron cambió el programa y
abrió Rust con la biblioteca y los ajustes del usuario, y al siguiente arranque los restos de Electron pasaron a la papelera. También
los dos casos de falla (un programa que Windows no puede abrir y uno que se cierra solo): los dos regresan a Electron enseguida.
**Sin probar:** la descarga desde un release real de GitHub (se probó con el archivo ya puesto) y una PC sin WebView2.
Etapa 6: recomendados, logos y pruebas.
Etapa 5: juegos y control. Con la biblioteca real (5,800 juegos, 43 plataformas) las respuestas de Rust son idénticas a las
de Node (2,448 pruebas del comparador) y también las 7,103 líneas de comandos (juegos y aplicaciones adicionales). Probado en Atlas
desde la interfaz: RetroArch, Dolphin, eden (Switch), un `.lnk` y un `.exe` abren, quedan al frente, Pandora se minimiza, se cierran
con el botón o solos, y Pandora vuelve al frente. **Sin probar:** la combinación del control (no había control conectado) y un acceso
de Steam que regresa enseguida. Los recomendados salen idénticos a Node en seis historiales (`recs.js`, 6/6) y los logos buscados coinciden (`logos.js`).
El plan completo está en las notas del proyecto, fuera del repositorio.
