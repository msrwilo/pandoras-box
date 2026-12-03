# Relevo de Pandora's Box: plan 1.4 a 1.6

Este archivo es la memoria de trabajo entre chats. Cada chat lo lee al empezar y lo actualiza al terminar.
No se instala en la app (el actualizador ignora `docs/` salvo `GUIA.md`).

## Reglas para cualquier chat

1. Hablar con Wilo en español, directo. No inventar: lo que no se probó se dice.
2. El código vive en GitHub (`msrwilo/pandoras-box`). La app instalada está en `E:\Pandora` y **se actualiza sola desde `main`** (lib/actualizar.js): lo que llega a `main` llega a su PC en menos de 30 minutos.
   - Trabajar cada etapa en una rama (`etapa-1-recientes`, etc.). Pasar a `main` solo cuando `npm test` pase y la etapa esté completa.
   - Para probar, Wilo usa Ajustes › Biblioteca › «Buscar actualización ahora». No copiar archivos a mano a `E:\Pandora`: el actualizador los regresaría a lo que hay en `main`.
   - Si cambian dependencias o la versión de Electron, la app no se actualiza sola: hay que armar zip. Evitarlo.
3. Nunca tocar `E:\Pandora\datos` (favoritos, estadísticas, marcas privadas) ni `E:\LaunchBox`. No borrar archivos: lo que sobre va a una carpeta papelera.
4. Pandora tiene reglas de diseño propias: cada tema respeta el estilo de su consola. No aplicar la guía de La Fortaleza.
5. La versión pública no lleva logos ni sonidos originales de consolas.
6. Todo cambio se anota en `docs/GUIA.md` (cómo se usa) y en este archivo (qué se hizo, qué falta). Subir la versión en `package.json` al cerrar cada etapa.
7. Al terminar el chat, o antes de quedarse sin espacio, actualizar la sección «Estado» de este archivo, subirlo, y darle a Wilo el **prompt exacto para el siguiente chat** y el modelo que conviene. Si la etapa no terminó, el prompt dice en qué punto quedó.
8. Antes de empezar, decirle a Wilo cuánto tiempo se calcula y cuánto de ese tiempo lo necesita presente.

## Datos que ya existen (no hay que buscarlos fuera)

- `lib/meta.js` ya lee de LaunchBox, por juego: `community` (calificación de la comunidad de LaunchBox, 0 a 5), `votes` (cuántos votos), `stars` (calificación del propio Wilo), `genres`, `developer`, `series`, `modes`, `maxPlayers`, `year`, `platform`.
- `datos/estadisticas.json` guarda por juego `{ plays, seconds, last }` (`last` = última vez jugado).
- `public/core.js` ya tiene entrada táctil base (`pointerdown`, `draggable`, clase `touch` en el body). De 29 temas con `home.js`, 23 mencionan puntero o clic; no se ha auditado cuáles funcionan de verdad.

## Etapas

### Etapa 0 (5 min, dentro del primer chat): confirmar que el actualizador funciona — HECHA (parcial: ver «Estado»)
La 1.3.0 se probó con un GitHub simulado, nunca contra el real. Revisar en `E:\Pandora\datos\registro.txt` las líneas «Actualización» o pedirle a Wilo que pulse «Buscar actualización ahora». Si falla, arreglar eso primero: todo lo demás depende de ello.

### Etapa 1: Recientes (versión 1.4.0) — modelo: Sonnet — HECHA, ver «Estado»
- Sección nueva «Recientes» en el inicio y su lista: los juegos jugados, del más reciente al más viejo, máximo 20. Sale de `estadisticas.json` (`last`), sin leer nada más, para que sea instantánea.
- Se puede mostrar u ocultar en Ajustes › Inicio, como las demás secciones. Si no hay partidas, la sección no aparece.
- Debe verse en los 30 temas (revisar cómo cada `home.js` pinta las secciones; lo ideal es que salga del mecanismo común, no tema por tema).
- Prueba en `test/pandora.test.js`: orden y límite de 20.

### Etapa 2: Táctil (versión 1.5.0) — modelo: Opus — HECHA (2a y 2b en la 1.4.1; 2c en la 1.4.2 y 1.4.3; repaso de pantallas en la 1.4.4; cierre en la 1.5.0)
Wilo usa una laptop 2K táctil y también toca la pantalla a través de Moonlight.
- 2a. Auditoría: lista escrita aquí de qué no responde al tacto, por pantalla (inicio de cada tema, listas, ficha, ajustes, teclado de búsqueda, visor de manuales, modo espectador, menús) y por tema. Preguntarle a Wilo qué funciones notó rotas y en qué temas.
- 2b. Lo común primero: tocar = elegir, deslizar = moverse, un «volver» y un acceso a Ajustes y Buscar visibles solo en modo táctil, favorito con toque largo, áreas de toque de buen tamaño.
- 2c. Temas, en tandas de unos 10 por chat. Cada tanda se sube y Wilo la prueba con el dedo antes de seguir.
- No romper control ni teclado. Lo táctil solo aparece cuando se toca la pantalla.

### Etapa 3: Recomendados (versión 1.6.0) — motor: Opus; pantalla: Sonnet — 3a y 3b HECHAS y en `main` como 1.6.0; falta el ajuste con la biblioteca real de Wilo y el cierre (ver «Estado»)
Solo recomienda juegos **instalados** que Wilo no ha jugado (o casi no).
- Fuente de calificación: la de la comunidad de LaunchBox, que ya está en la biblioteca. Metacritic no ofrece API pública. Si se quiere una segunda fuente (IGDB o RAWG, gratis con registro), el chat debe verificar en internet su estado y condiciones actuales antes de proponerla; va como mejora opcional, no como requisito.
- 3a. Motor en `lib/recomendar.js`, con pruebas. Puntaje = parecido (género, serie, desarrolladora, plataforma, época) × calificación ponderada por número de votos. Sin repetir sagas enteras: máximo 2 por serie en cada fila.
- 3b. Pantalla «Recomendados» con filas:
  1. Porque jugaste *(último juego)*
  2. Para ti (según todo tu historial, pesando el tiempo jugado)
  3. Para jugar acompañado (multijugador y cooperativo)
  4. En 3D
  5. En 2D
  6. Joyas que no has tocado (mejor calificados sin ninguna partida)
  7. Más de tus series favoritas
  8. Partidas cortas (arcade y similares), si los datos alcanzan
- 2D/3D no existe como dato en LaunchBox: se deduce de plataforma y género, con una lista de excepciones corregible. Decirle a Wilo que habrá errores al principio.
- Con poco historial, las filas 1 y 2 se apoyan en favoritos y en la calificación.

### Cierre
Zip de la versión final para Releases (partiendo del zip anterior, cambiando solo lo modificado) y notas del release.

## Auditoría táctil (2a), 21 nov 2026

Lo que dijo Wilo: nada está roto; el toque por Moonlight cae directo donde pone el dedo (la app recibe un dedo, no un ratón); lo siente poco fluido **en el inicio** y en general.

Lo que encontré en el código (antes de la 1.4.1):
- **Inicio, 29 de 30 temas:** no se podía deslizar. Solo había clics: tocar elige y tocar otra vez abre. Cambiar de sección o recorrer una lista larga pedía muchos toques. Solo el cubo tenía arrastre.
- **Arrastre común** (`core.js › draggable`, lo usan el cubo, la fila de plataformas y la lista de juegos): (1) al pasar el umbral de 10 px el contenido daba un salto de 10 px; (2) la velocidad salía de los últimos 6 eventos sin importar su edad, así que si el dedo se detenía antes de soltar, igual lanzaba; (3) no leía los puntos intermedios del movimiento.
- **Favorito:** solo con el botón LS; no había gesto.
- **Botón volver** de 34 px y pistas tocables de 28 px: chicos para el dedo. El resaltado `:hover` se quedaba pegado tras tocar.
- **Ajustes:** la lista ya se desplaza con el desplazamiento nativo del navegador (tiene inercia propia). No se tocó.
- **Ficha, visor, teclado de búsqueda, espectador y selector:** auditados en el cuarto chat (ver «Estado», 1.4.4).

## Estado

- 21 nov 2026 (segundo chat): **etapa 2 en curso. 2a y 2b hechas y en `main` como 1.4.1.** Falta la 2c (temas en tandas) y cerrar la etapa como 1.5.0.
  - Se subió a `main` antes de cerrar la etapa porque el actualizador solo baja `main` y el plan pide que Wilo pruebe con el dedo antes de seguir. La 1.5.0 se pone al terminar la 2c.
  - Wilo confirmó que la actualización real a la 1.4.0 funcionó: **etapa 0 probada completa.** Recientes funciona y no reportó fallas.
- **2b, qué se hizo (1.4.1):**
  - `core.js › draggable`: el contenido arranca en 0 al pasar el umbral (sin salto); la velocidad sale solo de los últimos 100 ms (si el dedo se detiene, no lanza); usa `getCoalescedEvents`; ignora un segundo dedo.
  - `core.js › swipeActions` (nuevo): en el inicio de los temas que solo entienden acciones, deslizar emite izquierda/derecha/arriba/abajo, un paso cada 7 rem en horizontal y 4,5 rem en vertical (el primero a media distancia), y al soltar con impulso hasta 6 pasos más, espaciados. Se corta si un paso abre otra pantalla. Solo dedo o lápiz; el ratón no. Un tema que haga su propio arrastre 1:1 debe declarar `ownTouch: true` y se apaga este.
  - `core.js › longPress` (nuevo) y un atajo global del clic: tras un deslizamiento o un toque largo, el clic de soltar no cuenta, aunque lo que estaba bajo el dedo se haya redibujado.
  - `app.js`: `swipeActions` en `#homeTheme` (todos menos el cubo); toque largo = favorito en la lista de juegos.
  - `cubo/theme.css` (es la hoja base de todos): `#homeTheme` con `touch-action: none`; en modo táctil las pistas tocables y el botón volver miden al menos 2,75 rem y el `:hover` no se queda pegado.
  - `docs/GUIA.md`: sección «Con el dedo». `package.json` en 1.4.1.
- **Qué se probó y cómo:** `npm test` pasa (5 de 5). Chrome sin pantalla, con toques simulados de dedo (DevTools, `Input.dispatchTouchEvent`) contra el servidor real y una biblioteca falsa de 30 juegos:
  - En los 30 temas: deslizar hace lo mismo que la flecha del teclado en cada eje (si la flecha mueve, el dedo mueve; si no, tampoco). Sin errores de JavaScript.
  - Arrastre medido: el primer movimiento tras el umbral es de 2 px, no de 12. Soltar tras 250 ms quieto da velocidad 0; soltar en movimiento sí lanza.
  - Toque largo marca y desmarca favorito sin abrir la ficha. Botones de 39 px de alto.
  - En disco, esfera, luna y naranja, «derecha» entra a la sección (así lo hace también la flecha) y, si la sección tiene un solo elemento, abre su lista. Con el dedo pasa igual: un deslizamiento largo hacia la izquierda puede terminar abriendo una lista. Revisar en la 2c si conviene que en esos temas el dedo no entre solo.
- **Qué NO se probó:** con la pantalla táctil real de la laptop ni por Moonlight; la sensación (si los pasos de 7 y 4,5 rem se sienten bien) solo la puede juzgar Wilo; ficha, manuales, teclado de búsqueda y espectador con el dedo.
- **Pendiente de Wilo:** actualizar («Buscar actualización ahora»), y con el dedo en el inicio de su tema: deslizar a los lados y arriba/abajo, soltar con impulso, dejar el dedo quieto en un juego de una lista. Decir qué tema usa y si los pasos se sienten muy cortos, muy largos o bien.
- **2c, cómo seguir:** en los temas cuyo inicio es una fila o rueda (donde el contenido debería ir pegado al dedo, no a pasos), cambiar a arrastre 1:1 con `draggable` + `Spring` + `project`, como el cubo, y declarar `ownTouch: true`. Tandas de unos 10 temas por chat, empezando por el que Wilo usa.
- 21 nov 2026 (tercer chat): **2c, primera tanda, hecha y en `main` como 1.4.2.** Misma razón que la 1.4.1 para subir a `main` antes de cerrar la etapa.
  - Lo que dijo Wilo de la 1.4.1 (probada con el dedo en la laptop y por Moonlight): usa el **cubo**; los pasos se sienten bien, pero «le falta un poquito de inercia para que se sienta el peso». Pidió que en disco, esfera, luna y naranja el dedo no entre solo.
  - **Cubo** (`app.js › cubeHome.initDrag`): al soltar lanza mucho más (`project(v, 0.996)` en vez de 0.99; antes un deslizamiento normal no pasaba de una cara), hasta 8 caras; cada cara que pasa suena; el título cambia en vivo mientras arrastras; el eje (girar o inclinar) se fija al empezar; inclinar respeta el impulso y se estira con resistencia en los extremos; tocar mientras gira lo detiene sin abrir; un toque siempre termina de llegar a una cara (antes podía quedar a medio giro).
  - **`core.js › dragRow`** (nuevo, en `api.dragRow` para los temas): fila o rueda pegada al dedo en un eje, lo elegido cambia en vivo, al soltar sigue con inercia (`0.996`, máximo 12 elementos) sonando en cada elemento, banda elástica en los extremos, tocar detiene. Modo `free` (la fila se mueve sin cambiar lo elegido, como Switch). Marca su elemento con `data-own-touch="x|y"`: `swipeActions` le deja ese eje y sigue atendiendo el otro (revisa la ruta del evento, porque algunas filas rehacen sus elementos a media gesto). Solo dedo o lápiz. Escucha el soltar en la ventana para no quedarse trabada.
  - `draggable` ahora también se traga el clic de soltar tras arrastrar.
  - `swipeActions` acepta `allow(acción)`; un tema declara `noSwipe(a)` para los pasos que no se dan con el dedo.
  - **Temas con arrastre 1:1** (10): barra (categorías a los lados y elementos arriba/abajo, en un escenario nuevo `.xmb-stage`), mosaicos (`free`), alas, vapor, vitrina, monolito (cada fila y las filas), manzana (cada fila y las filas), paneles (cada panel; su lista ahora tiene `touch-action: pan-y` y se desplaza nativa), órbita (`.sa-moons` ya recibe el dedo y va antes que la barra), volumen. En vapor, vitrina, monolito y manzana la fila ahora se ve estirarse antes del primer elemento.
  - **Disco, esfera, luna y naranja:** `noSwipe` impide que el dedo entre a una sección o abra algo; para eso se toca.
  - `docs/GUIA.md` («Con el dedo») actualizada. `package.json` en 1.4.2.
- **Qué se probó (tercer chat) y cómo:** `npm test` pasa (5 de 5). Chrome sin pantalla con toques de dedo por DevTools contra el servidor real y una biblioteca falsa de 72 juegos en 12 plataformas (arnés fuera del repo):
  - Cubo: arrastre lento avanza una cara con título en vivo; lanzar avanza varias; tocar mientras gira lo detiene en una cara y no abre; golpe corto hacia arriba va a Espectador; arrastre vertical corto regresa sin cambiar nada.
  - Barra, alas, vapor, vitrina, monolito, manzana, órbita, volumen: arrastre lento elige en vivo, lanzar recorre varios y regresa, tocar detiene a medio camino, deslizar en el otro eje sobre la fila sigue cambiando de sección. Mosaicos: la fila se desplaza y lo elegido no cambia hasta tocar.
  - Disco, esfera, luna, naranja: deslizar largo o lanzar en cualquier dirección ya no sale del inicio.
  - Los 30 temas: gestos en los dos ejes y flechas del teclado, **sin errores de JavaScript**; el teclado sigue moviendo igual. En Órbita, tocar pestañas y opciones sigue funcionando.
- **Qué NO se probó:** nada con la pantalla táctil real ni por Moonlight; la sensación de peso e inercia solo la puede juzgar Wilo. En **paneles** no se pudo medir el lanzamiento: el Chrome sin tarjeta gráfica entrega un movimiento cada 200-350 ms con ese tema; el arrastre lento sí se probó. El control con gamepad no se probó (no hay uno aquí), aunque su código no se tocó.
- **Pendiente de Wilo:** «Buscar actualización ahora» (1.4.2). En el cubo: girar lento, lanzar fuerte, tocar mientras gira, inclinar con un golpe corto. Decir si la inercia ya tiene peso, si lanza demasiado o poco. Si puede, probar uno o dos temas de la tanda (por ejemplo Barra o Manzana) y uno de los cuatro que ya no entran solos.
- **2c, siguiente tanda:** temas que quedan con pasos y cuyo diseño puede pedir arrastre 1:1: **tarjeta** (abanico), **lavanda** (cartuchos en fila), **plaza** (semicírculo), **canales** (cuadrícula por páginas: deslizar de página pegado al dedo), **torres**, **doble**, **relieve**, **anillo**. Los de texto o lista con cursor (basic, símbolo, gris, pantalla, ficha, rojo, índigo) probablemente se quedan con pasos; decidirlo al revisar cada uno. Usar `api.dragRow` (ver el uso en vapor, monolito o mosaicos). Después: repaso con el dedo de ficha, visor de manuales, teclado de búsqueda, espectador y selector; luego cerrar la etapa como 1.5.0.
- 21 nov 2026 (cuarto chat): **2c, segunda tanda, hecha y en `main` como 1.4.3.** Con esto la 2c queda completa para los temas de fila o rueda.
  - Lo que dijo Wilo de la 1.4.2: el cubo «ya tiene peso» y todo funciona bien en todos los temas. No hubo que ajustar nada.
  - **`core.js › dragRow`**: dos opciones nuevas. `invert` (una perilla que va con el dedo en vez de contenido que se arrastra; con `maxFling: 0` se queda donde se suelta) y `paging` (páginas completas: un golpe de más de 250 px/s pasa una página aunque el dedo haya recorrido poco; si no, regresa o avanza según pase de la mitad).
  - **Tarjeta**: el abanico va pegado al dedo (paso 7,2 rem). `.tg-deck` ahora recibe el dedo en toda la pantalla (antes tenía `pointer-events: none`), así se arrastra desde cualquier parte.
  - **Lavanda**: la fila de cartuchos va pegada al dedo (11,6 rem). El interruptor de secciones se arrastra arriba/abajo con `invert` y `maxFling: 0`: la perilla va con el dedo. `pickSec` cambia de sección sin el sonido de error.
  - **Plaza**: el semicírculo gira con el dedo (12,9 rem, lo que mide un paso cerca del centro). La tira de íconos de abajo es `free` (se desplaza sin cambiar lo elegido); su Spring `strip` ahora guarda directamente el primer ícono visible (`lead()`), y si el dedo la dejó en otro lugar, se queda ahí mientras lo elegido siga a la vista.
  - **Canales**: la página va pegada al dedo con `paging`; se queda la misma casilla en la página nueva. No se mueve con la vista previa abierta. `.wii-pages` ahora mide toda la pantalla para recibir el dedo entre canales. Arriba/abajo sigue a pasos (filas).
  - **Torres**: la lista de secciones va pegada al dedo en vertical (4,2 rem); para entrar se toca. Los cubos son `free` en vertical por filas (16,2 rem), con la misma regla que plaza (`rowLead()`).
  - **Doble**: los botones de abajo van pegados al dedo (15,4 rem).
  - **Relieve**: los íconos son `free` en horizontal por columnas (9,6 rem), misma regla (`lead()`). El deslizador «3D» se arrastra con el dedo (código propio, no `dragRow`; marca `data-own-touch="y"`): suena en cada cuarto y al soltar queda en el cuarto más cercano, igual que LT/RT, y se guarda.
  - **Anillo**: se queda con pasos. Es una lista con cursor; cada paso del dedo (4,5 rem) mide casi un renglón (4,2 rem), y sus pestañas son una franja de 3 rem donde un arrastre 1:1 casi no tendría dónde agarrar.
  - `docs/GUIA.md` («Con el dedo») actualizada. `package.json` en 1.4.3.
- **Qué se probó (cuarto chat) y cómo:** `npm test` pasa (5 de 5). Chrome sin pantalla (1920×1080, 1 rem = 20 px) con toques de dedo por DevTools contra el servidor real y una biblioteca falsa de 132 juegos en 22 plataformas (16 consolas, para tener filas largas). Arnés fuera del repo, en puppeteer-core:
  - Tarjeta, lavanda, plaza (semicírculo), doble: arrastre lento de dos elementos elige el segundo; lanzar recorre hasta el final; lanzar de regreso y tocar lo detiene a medio camino sin abrir; teclado y cambio de sección siguen.
  - Plaza (tira), torres (cubos), relieve (íconos): el contenido sigue al dedo (266/276, 476/486 y 278/288 px; la diferencia son los 10 px del umbral); soltar quieto deja una columna o fila exacta; lanzar avanza más; lo elegido no cambia hasta tocar, y al tocar la cuadrícula no salta.
  - Lavanda (perilla): arrastrar dos renglones cambia dos secciones; un golpe corto cambia solo una (sin inercia); tocar una etiqueta sigue funcionando.
  - Canales: la página sigue al dedo (290 de 300 px); soltar quieto antes de la mitad regresa; arrastrar más de la mitad pasa; un golpe corto de 120 px pasa de página; en la última página no pasa; con la vista previa abierta el dedo no mueve páginas.
  - Torres (lista): arrastrar dos renglones cambia dos secciones sin entrar. Relieve (deslizador): abajo del todo = 0 y se guarda; a la mitad queda en 0,5.
  - Los 30 temas: gestos lentos y lanzados en los dos ejes en tres alturas de pantalla, **sin errores de JavaScript** y sin salir del inicio (el cubo va a Espectador con un golpe vertical, como antes).
  - Teclado: la misma secuencia de 15 teclas en los 8 temas de la tanda, contra `main` sin los cambios: mismo elemento elegido y misma posición (solo difieren 1 px de animaciones en curso, también en anillo, que no se tocó). «Derecha, abajo, izquierda, arriba» no regresa al punto de partida en disco, esfera, luna, manzana, mosaicos y naranja, **igual que en `main`**: no es de esta tanda.
- **Qué NO se probó:** nada con la pantalla táctil real ni por Moonlight; la sensación solo la juzga Wilo. El gamepad (no hay uno aquí; su código no se tocó). No se revisaron con el dedo los temas de lista con cursor (basic, símbolo, gris, pantalla, ficha, rojo, índigo): siguen a pasos como en la 1.4.1.
- **Pendiente de Wilo:** «Buscar actualización ahora» (1.4.3). Probar con el dedo al menos tarjeta, lavanda (fila y perilla), canales (pasar página con golpe corto) y relieve (cuadrícula y deslizador 3D). Decir si algo se siente raro.
- 21 nov 2026 (cuarto chat, después de la 1.4.3): **repaso con el dedo de ficha, visor, teclado de búsqueda, espectador y selector, en `main` como 1.4.4.**
  - **Auditoría** (biblioteca falsa con capturas, caja, manual PDF de 8 páginas y videos de 4 s en Sega Genesis):
    - Ficha: los botones miden 88 px o más y se tocan; la descripción se desplaza nativa con el dedo (160 px en un arrastre de 175). Sin cambios.
    - Selector («Más» → Manual, Serie, Favorito): filas de 60 px, tocar elige. Sin cambios.
    - Teclado de búsqueda: la pista «Buscar» (55 px) lo abre; teclas de 102×72 px; tocar escribe, «Borrar» borra, «Listo» cierra. Sin cambios en el teclado.
    - **Espectador: el dedo no hacía nada** (solo el botón volver). **Visor de imágenes y manual: deslizar no hacía nada** (tocar las mitades sí pasaba).
    - **Deslizar a los lados sacaba al navegador de la página** (gesto de «atrás» de Chrome) en las pantallas sin `touch-action: none`: teclado, ficha y, en el arnés, también el cubo. En Pandora instalada probablemente no pasa (la ventana de Electron carga una sola dirección y no tiene página anterior), pero no se pudo comprobar aquí.
  - **Arreglos:**
    - `core.js › swipeActions`: opción `once` (un solo paso por deslizamiento).
    - `app.js`: `swipeActions` en `#spectator` (a los lados = video siguiente/anterior; arriba/abajo = filtro; `once`, sin inercia) y en `#viewer` (a los lados = imagen o página; arriba/abajo solo en el manual por páginas; nada en video, que usa sus controles). Tocar el espectador (dedo, no ratón) abre la ficha. Ninguno responde si hay encima un menú, el teclado, el selector o el visor (`overlayOpen()`).
    - `cubo/theme.css`: `html, body { overscroll-behavior: none; }` (sin gestos del navegador); `#spectator, #viewer { touch-action: none; }` y `#viewer .pdf-scroll { touch-action: pan-y; }` (el manual a lo ancho conserva su desplazamiento nativo).
  - `docs/GUIA.md` («Con el dedo») actualizada. `package.json` en 1.4.4.
- **Qué se probó (1.4.4):** `npm test` pasa (5 de 5). Con toques de DevTools: en el espectador, a los lados cambia de video en las dos direcciones, un golpe largo vertical cambia el filtro una sola vez, tocar abre la ficha. En el visor: a los lados pasa una imagen (un golpe largo también solo una), tocar la mitad derecha o izquierda sigue funcionando, el botón volver lo cierra. En el manual (doble página): a los lados y hacia arriba pasa de página. Deslizar sobre el teclado ya no sale de la app ni escribe. Los 30 temas, otra vez sin errores y sin salir del inicio.
  - Nota del arnés: «derecha, abajo, izquierda, arriba» en monolito a veces regresa y a veces no, **también en `main`** (3 de 3 corridas en `main`, 1 de 3 en la 1.4.4): sale de la inercia medida en un Chrome sin tarjeta gráfica. Solo con teclado, monolito es igual a `main`.
- **Qué NO se probó (1.4.4):** nada con pantalla táctil real ni Moonlight; el gamepad. Un toque justo después de deslizar (menos de ~0,4 s) se ignora a propósito (`swallowClick`), así que tocar muy rápido tras pasar una imagen puede no contar. Con el dedo no hay acercar ni mover el manual acercado (solo con LT/RT y la palanca): no se hizo.
- **Pendiente de Wilo:** «Buscar actualización ahora» (1.4.4) y probar con el dedo la 1.4.3 (tarjeta, lavanda, canales, relieve…) y el espectador, el visor de imágenes y el de manuales. Si todo va bien, el siguiente chat cierra la etapa 2 como 1.5.0.
- **Cómo sigue la etapa 2:** solo falta el visto bueno de Wilo. Con él: ajustar lo que reporte, poner `package.json` en 1.5.0, anotar el cierre aquí y en `GUIA.md`, subir a `main`, y pasar a la etapa 3 (motor de recomendados, Opus).
- 22 nov 2026 (quinto chat): **etapa 2 cerrada como 1.5.0 y en `main`.**
  - Lo que dijo Wilo de la 1.4.3 y la 1.4.4: el desplazamiento se siente bien y no hace falta cambiarlo; espectador, visor de imágenes y visor de manuales responden con el dedo como se describe. Pidió una sola cosa: poder salir de la aplicación desde Ajustes en la vista principal.
  - **Salir** (antes solo existía al final de la pestaña Biblioteca del menú, difícil de encontrar con el dedo):
    - `app.js › Menu.quitBtn`: botón «Salir» en la cabecera del menú de Ajustes (arriba a la derecha), en los 30 temas. Dos toques: el primero lo pone en rojo con «Toca otra vez para salir» y regresa solo a los 3 s. Solo en la app instalada (`window.pandora.app`).
    - `themeAPI.quit` (null fuera de Electron). `sections()` agrega «Salir de Pandora's Box» a la sección Ajustes del inicio (27 temas); barra, mosaicos (botón de abajo) y paneles («Sistema») lo agregan a mano. Ícono nuevo `power`. En el cubo la cara de Ajustes abre directo el menú, donde está el botón. Canales: sus botones redondos abren el menú.
    - `cubo/theme.css`: `.mquit` (2,75 rem de alto, toma el color del texto de cada tema). `luna/theme.css`: ajuste para su barra de título.
  - `docs/GUIA.md` (sección Ajustes) y `package.json` en 1.5.0.
- **Qué se probó (1.5.0):** `npm test` pasa (5 de 5). Chrome sin pantalla con toques de DevTools y `window.pandora` simulado: en los 30 temas el botón aparece, el primer toque no cierra, el segundo llama a salir, sin errores de JavaScript; en el cubo, tras 3 s sin segundo toque regresa a «Salir». Capturas de la cabecera en cubo, luna, mosaicos, basic, símbolo, gris, pantalla y rojo: no choca con el título. El elemento del inicio se encontró recorriendo con flechas en luna, barra, paneles, disco y tarjeta; en mosaicos se comprobó el botón con el ícono de encendido.
- **Qué NO se probó (1.5.0):** que `app.quit()` cierre de verdad la ventana de Electron (aquí no hay Electron; el código de `main.js` que lo hace ya existía y no se tocó). Con pantalla táctil real.
- 22 nov 2026 (quinto chat, después de la 1.5.0): **etapa 3a (motor) hecha** en la rama `etapa-3-recomendados`. (La 3b la terminó el sexto chat y todo quedó en `main` como 1.6.0; ver más abajo.)
  - **`lib/recomendar.js`** (sin dependencias, no lee disco). `crear({ juegos, plataformas, stats, favoritos, excepciones, ahora }, opciones)`:
    - `juegos`: `lib.games` (Map o lista, juegos de `meta.normalizeGame`); `plataformas`: `lib.platforms` (usa `name`, `category`, `generation`, `year`); `stats`: `estadisticas.json`; `favoritos`: `favoritos.json` (incluye las series `s:<nombre>`); `excepciones`: correcciones de 2D/3D de Wilo, `{ "<id>": "2d" }` o `{ "t:<título normalizado>": "3d" }` (pensado para un futuro `datos/dimensiones.json`).
    - Devuelve métodos por fila: `porqueJugaste`, `paraTi`, `acompanado`, `en3D`, `en2D`, `joyas`, `series`, `cortas` (cada uno `{ id, titulo, juegos: [{ id, juego, puntaje, razon }] }` o `null` si queda vacía), y `todas(n)` con las 8 en el orden de la pantalla, sin vacías y sin repetir un juego entre filas.
    - Cada juego trae `razon`, una frase corta para la pantalla («Misma serie: Sonic», «De Capcom, como Mega Man X», «Cooperativo, hasta 4 jugadores», «4,6 de 5 · 320 votos»).
  - **Decisiones que tomé (Wilo puede corregirlas):**
    - **Instalado** = tiene ruta de aplicación en LaunchBox (`appPath` o versiones adicionales). No se comprueba que el archivo exista en disco (sería lento con miles de juegos). Se puede pasar otra regla en `opciones.instalado`.
    - **Sin jugar o casi** = menos de 20 min y no más de 2 partidas, sumando LaunchBox (`PlayCount`, `PlayTime`) y Pandora (`estadisticas.json`). «Joyas» exige cero partidas.
    - **Ports:** si un título ya se jugó de verdad en una consola, no se recomienda el mismo título en otra (se compara el título sin región ni signos). En cada fila va un solo juego por título.
    - **Calificación:** promedio bayesiano con 15 votos de confianza hacia la media de la biblioteca; sin calificación = media − 0,4. Si Wilo calificó el juego (estrellas), cuenta la mitad. El factor de calidad es (calificación/5)².
    - **Parecido** (0 a 1): género 35 % (Jaccard), serie 25 %, desarrolladora 15 %, plataforma 10 % (misma = 1; misma generación y tipo = 0,6; mismo tipo = 0,3), época 15 % (se pierde en 10 años). «Porque jugaste» pide un parecido mínimo de 0,3.
    - **Perfil de «Para ti»:** los 25 juegos con más peso; peso = ln(1 + minutos) × qué tan reciente (mitad cada 180 días, mínimo 25 %) + 1,5 si es favorito. Afinidad = 60 % el parecido más fuerte + 40 % el promedio. Sin historial, «Para ti» ordena solo por calificación y «Porque jugaste» usa el favorito con más peso («Porque te gusta…»), o no aparece.
    - **Acompañado:** multijugador o cooperativo (cooperativo × 1,15). **Series favoritas:** series con más tiempo jugado o marcadas como favoritas. **Cortas:** plataformas de tipo Arcade y géneros Pinball y Laberinto; solo aparece con 5 o más.
    - **2D/3D** (`dimension`): por plataforma (listas `PLAT_2D` y `PLAT_3D`), género para las mixtas (PlayStation, Saturn, Dreamcast, DS, DOS y Windows) y una lista `EXCEPCIONES` por título (Star Fox, Doom, Tekken, Symphony of the Night, Metal Slug, peleas 2D, etc.). Si no se sabe, `null` y el juego no entra a esas filas. **Habrá errores al principio:** decirle a Wilo cuando se vea la pantalla.
  - **Pruebas:** `test/recomendar.test.js` (9 pruebas) y `npm test` ahora corre los dos archivos: 14 de 14 pasan. Cubren calificación ponderada, quién es candidato, porque jugaste (serie primero, máximo 2 por serie, parecido mínimo), poco historial, tiempo jugado, acompañado, joyas, cortas, 2D/3D con excepciones, filas sin repetir, y 20 000 juegos en menos de 3 s (medido: unos 250 ms).
- **Qué NO se probó (3a):** con la biblioteca real de Wilo (no la tengo aquí): no sé si las recomendaciones se sienten bien ni cuántos errores de 2D/3D habrá. No hay pantalla ni ruta del servidor todavía: nada de esto se ve en la app.
- **Etapa 3, cómo seguía (3b, Sonnet; HECHA, ver el sexto chat):** en la rama `etapa-3-recomendados`:
  1. `server.js`: ruta `/api/recomendados` que llame a `recomendar.crear({ juegos: lib.games, plataformas: lib.platforms, stats, favoritos: favorites, excepciones })` y devuelva `todas(20)` con `publicGame(juego)` (con medios). Calcularlo al pedirlo (250 ms con 20 000 juegos), o guardarlo hasta que cambien la biblioteca, `stats` o `favorites`. `excepciones` sale de `datos/dimensiones.json` si existe (no crearlo si no hace falta; nunca tocar otros archivos de `datos`).
  2. Pantalla «Recomendados» con las filas, en el mecanismo común del inicio (como Recientes en la 1.4.0: sección nueva en `sections()`, que se pueda ocultar en Ajustes › Inicio) para que salga en los 30 temas; cada juego muestra su `razon`. Debe funcionar con control, teclado y dedo (usar `dragRow` en las filas).
  3. Opcional: una forma de corregir 2D/3D desde la ficha (escribe `datos/dimensiones.json`).
  4. `GUIA.md` (sección «Recomendados», con la advertencia de errores de 2D/3D), versión 1.6.0, pasar la rama a `main`. Después, el «Cierre» del plan (zip para Releases).
- 22 nov 2026 (sexto chat): **etapa 3b hecha y en `main` como 1.6.0** (la rama `etapa-3-recomendados` quedó igual que `main`). Falta que Wilo la pruebe con su biblioteca real.
  - **`server.js`:** `/api/recomendados` devuelve las filas con sus juegos (`publicGame`, con medios, más `razon`); `/api/recomendados?resumen=1` solo `{ id, titulo, count }` por fila. `/api/library` trae `recs` (el resumen). El resultado se guarda hasta que cambie la biblioteca, una partida (`onEnd`), un favorito o un borrado de datos (`recsVer`). `excepciones` sale de `datos/dimensiones.json` si existe (solo se lee; no se crea). Medido con 19 800 juegos falsos: 0,3 s la primera vez que se pide `/api/library` (calcula), 3 ms después.
  - **Pantalla `screens.recs`** (`app.js`, `index.html` `#recs`, estilos al final de `cubo/theme.css`, que usa variables y por eso toma los colores de cada tema): filas de tarjetas (caja, o cartucho, o captura, o el título si no hay imagen), título de la fila, y abajo el juego elegido con plataforma, año, géneros, jugadores y su `razon`. Arriba/abajo cambian de fila (se recuerda la columna de cada una), izquierda/derecha y LB/RB de juego, A ficha, X jugar, LS favorito, B regresa. Dedo: `dragRow` por fila (eje x) y `dragRow` vertical sobre el contenedor para las filas; tocar otra tarjeta la elige, tocar la elegida abre la ficha, toque largo = favorito. Al volver de la ficha se queda donde estaba. Al reiniciar la app desde esta pantalla vuelve al inicio (`saveLast` la trata como Espectador).
  - **Inicio:** `themeAPI.recs` y `openRecs`, `sections()` agrega «Recomendados» después de «Recientes» (los 25 temas que usan `sections()`); a mano en cubo, barra, canales, mosaicos y paneles. Ícono `recs` (estrella). Ajustes › Inicio › Recomendados la oculta. Se actualiza el resumen tras cada partida y al borrar favoritos o estadísticas (`refreshRecs`).
  - **Aparte, un error que ya estaba en `main`:** en el cubo, al llegar a Géneros, Desarrolladoras o Series con la entrada «Todas las…» entre las primeras 12, el título de abajo fallaba (`fmtN(undefined)`). Se arregló filtrando esa entrada (`app.js › caption`).
  - **`GUIA.md`:** sección «Recomendados» (filas, controles, cómo se elige y la advertencia de errores de 2D/3D, y cómo forzar uno en `datos/dimensiones.json`); «Con el dedo» y la tabla de Ajustes actualizadas. `package.json` en 1.6.0.
- **Qué se probó (sexto chat) y cómo:** `npm test` pasa (14 de 14; la prueba del servidor ahora revisa `/api/recomendados`, su resumen y que ningún juego se repita entre filas). Chrome sin pantalla (1920×1080) contra el servidor real y una biblioteca falsa de 142 juegos en 9 plataformas (arnés fuera del repo, puppeteer-core):
  - **Cubo, teclado:** abrir Recomendados desde el inicio, moverse en las dos direcciones, la columna se recuerda al cambiar de fila, A abre la ficha, B regresa a la misma tarjeta, B de nuevo al inicio, F marca y desmarca favorito.
  - **Cubo, dedo (toques de DevTools):** arrastre lento de dos tarjetas elige la tercera; lanzar recorre varias; arrastre vertical cambia de fila y regresa; un arrastre vertical corto no cambia nada; tocar otra tarjeta la elige sin abrir; tocar la elegida abre la ficha; toque largo marca favorito sin abrir la ficha.
  - **Los 30 temas:** «Recomendados» sale en el inicio y abre la pantalla en los 30, **sin errores de JavaScript** (27 se encontraron recorriendo con flechas; Torres, Símbolo y Relieve se comprobaron aparte porque piden dos A seguidas o E/Q para cambiar de sección). Capturas de la pantalla en basic, manzana, gris y naranja: legible con los colores de cada uno.
  - Con imagen de caja real: se ve contenida en la tarjeta. Ocultar la sección en Ajustes › Inicio la quita del cubo.
- **Qué NO se probó (sexto chat):** con la biblioteca real de Wilo (no sé si las recomendaciones se sienten bien, cuántos errores de 2D/3D hay, ni cómo se ven las tarjetas con sus cajas reales de distintas formas); con pantalla táctil real ni Moonlight (solo toques simulados de DevTools); con control; en Electron instalado. Con el dedo no se tocó la entrada «Recomendados» en el inicio de cada tema (es el mismo mecanismo de Recientes). No hice la pantalla para corregir 2D/3D desde la ficha (era opcional): por ahora se corrige en `lib/recomendar.js › EXCEPCIONES` o a mano en `datos/dimensiones.json`.
- **Pendiente de Wilo:** «Buscar actualización ahora» (1.6.0), abrir Recomendados en su tema y decir: (1) qué juegos salieron mal en 2D o 3D (título y consola); (2) qué recomendaciones no tienen sentido y por qué; (3) si las filas se sienten bien con el dedo y con el control; (4) si falta o sobra alguna fila. Con eso se ajustan `EXCEPCIONES` y los pesos de `lib/recomendar.js`.
- **Cómo sigue:** (1) con lo que diga Wilo, ajustar excepciones 2D/3D y recomendaciones, en `main` (1.6.1, 1.6.2…); (2) opcional: corregir 2D/3D desde la ficha, escribiendo `datos/dimensiones.json`; (3) «Cierre»: zip de la versión final para Releases (partiendo del zip anterior, cambiando solo lo modificado) y notas del release. Modelo: Sonnet para ajustes y cierre; Opus solo si hay que repensar el motor.
- Pendiente aparte: anotar Pandora en la bóveda de Obsidian (Wilo debe decir en qué carpeta van sus notas de Pandora).
- 28 nov 2026 (séptimo chat): **1.6.1 en `main`** (la rama `etapa-3-recomendados` queda igual que `main`; en GitHub no existía y se creó).
  - Wilo reportó que vio Recomendados funcionando pero que otro día ya no aparecían, y no dio lista de juegos mal clasificados ni de recomendaciones sin sentido (los campos del prompt llegaron vacíos). **Causa no confirmada.** Lo único que se encontró en el código: si `lib/recomendar.js` lanzaba un error, `server.js › recs()` guardaba la lista vacía y no reintentaba hasta que cambiara la biblioteca, una partida o un favorito.
  - **Arreglo (1.6.1):** con error ya no se guarda nada (se reintenta en la siguiente petición) y el motivo queda en `datos/registro.txt` («Recomendados: error al calcular…»); además se anota una línea con filas y juegos cuando cambia el resultado. Prueba nueva en `test/pandora.test.js` (falla simulada y recuperación). `npm test`: 14 de 14.
  - Aparte, se probó el motor con 300 bibliotecas aleatorias de 400 juegos con campos vacíos o raros: cero errores.
  - **Cierre:** `PandorasBox-1.6.1-win-x64.zip` (131,8 MB) armado desde el zip de la v1.3.0 cambiando solo lo modificado (35 archivos: los de `app/` que difieren, `lib/recomendar.js` y `docs/GUIA.md` nuevos, y `LEEME.txt` puesto al día). Electron 39.8.10 y `node_modules` sin cambios. **Publicarlo en Releases no se pudo:** la sesión no tiene permiso para crear releases (HTTP 403). Lo publica Wilo a mano (tag `v1.6.1`, notas en el mismo mensaje del chat).
  - **No se probó:** el zip instalado en Windows; con pantalla táctil real; con la biblioteca real de Wilo.
  - **Pendiente de Wilo:** (1) «Buscar actualización ahora» (1.6.1); (2) si Recomendados vuelve a faltar, mirar `E:\Pandora\datos\registro.txt` (líneas «Recomendados») y Ajustes › Inicio › Recomendados; (3) la lista de juegos 2D/3D mal clasificados y recomendaciones sin sentido, para ajustar `EXCEPCIONES` y pesos (1.6.2…); (4) publicar el release.
- 2-3 dic 2026 (octavo chat, en Atlas): **1.6.2 en `main`** (la rama `etapa-3-recomendados` queda igual que `main`).
  - **Ojo, rutas nuevas (mudanza del 2 dic):** la app instalada ya no está en `E:\Pandora` sino en `D:\proyectos\pandora\OUTPUT\Pandora` (sus datos en `...\Pandora\datos`). El repositorio clonado está en `D:\proyectos\pandora\OUTPUT\pandoras-box`. LaunchBox sigue en `E:\LaunchBox`. Las reglas 2 y 3 de arriba valen igual con la ruta nueva.
  - **Por qué no le llegó la 1.6.1 a Wilo:** no es falla. El actualizador revisa 60 s después de abrir Pandora y luego cada 30 min; desde que salió la 1.6.1 (28 nov) Pandora solo se abrió el 2 dic unos segundos (prueba de la mudanza). La app instalada seguía en 1.6.0 (`0d2a514`), con `autoUpdate: true`.
  - Wilo otra vez no mandó lista de errores (los campos del prompt llegaron vacíos). Como este chat corrió en Atlas, **se corrió el motor contra su biblioteca real** (5,800 juegos, 43 plataformas, solo lectura de `E:\LaunchBox` y `datos`) con un arnés fuera del repo, se revisó a mano la clasificación 2D/3D de las plataformas mixtas y las 8 filas, y se corrigió lo que estaba mal:
    - **Excepciones que se pasaban de largo:** «doom» atrapaba *Doom Troopers*; «rayman» atrapaba Rayman 2/3, Rush, Arena y Raving Rabbids; «metal slug» atrapaba *Metal Slug 3D*; «oddworld» atrapaba *Stranger's Wrath*. Toshinden, MK4, Tomb Raider, Ready 2 Rumble y Wetrix salían 3D en Game Boy; Virtua Fighter 2 (Genesis) y Virtua Fighter Animation (Master System) también.
    - **Regla de consolas 3D** (y Dreamcast y generación 6+): antes bastaba un género «2D» (Puzle) sin uno «3D» para mandar a 2D; eso metía Banjo-Kazooie/Tooie, Conker, Blinx, Katamari, ICO, Killer7, Blood Omen 2, Pikmin 3, Captain Toad, Twilight Princess HD, Ecco DotF. Ahora es 2D solo si **todos** sus géneros son de 2D (puzle, pinball, mesa, casino…).
    - **Windows:** con el género no se distinguen los indies; lista nueva de ~60 títulos 2D solo para Windows (Stardew, Undertale, Deltarune, Blasphemous, Bloodstained, Guacamelee, Hotline Miami, Isaac, Diablo II, Fallout 1-2, Monkey Island SE, South Park RPG…) y algunos 3D que quedaban sin saber (Portal, RiME, Brothers, Superliminal, Unfinished Swan, Donut County, Goose Game, Monopoly).
    - Otros: Panzer Dragoon (las 3) y NiGHTS 3D; Ikaruga, Psyvariar 2, Demon Front, Zupapa 2D; Power Stone y Ready 2 Rumble 3D y JoJo (Dreamcast) 2D.
    - **Criterio escrito** en el código y en `GUIA.md`: 2D = se juega en un plano con gráficos dibujados (de lado, desde arriba o isométrico); los de lado con gráficos 3D (2,5D) cuentan como 2D.
    - **Repetidos:** «Legend of Zelda, The: Link's Awakening DX» y «The Legend of Zelda: Link's Awakening DX» salían juntos en «En 2D». `normTitulo` ahora pasa «X, The» a «The X».
    - **«Porque jugaste»:** un juego de la otra dimensión pesa ×0,7 (`DEFAULTS.otraDimension`). Antes, tras Metal Slug X salían Spyro 2 y Ratchet & Clank.
  - Resultado con la biblioteca real: 143 juegos cambian de dimensión. Quedan sin saber (no entran a las filas 2D/3D) solo Daphne (14, video interactivo), Virtual Boy (10) y *Her Story* (Windows, video). El motor tarda 0,3 s.
  - **Lo que el arnés NO juzga:** la clasificación se revisó título por título de memoria, no contra una fuente; puede quedar alguno dudoso (p. ej. Hades y Cult of the Lamb quedaron 3D; Bastion, Diablo II y Don't Starve, 2D).
  - `npm test`: 16 de 16 (pruebas nuevas: los errores de arriba y el peso de la otra dimensión). `GUIA.md` y `package.json` (1.6.2) al día.
  - **No se probó:** la pantalla con la 1.6.2 abierta en Electron (no se abrió Pandora en Atlas para no estorbarle a Wilo); con el dedo ni con control. Las filas solo se revisaron como texto.
  - **Cierre (hecho):** el release v1.6.1 nunca se publicó (en GitHub el último es v1.3.0) y su zip quedó en el equipo del séptimo chat, así que se armó de nuevo desde el zip de la v1.3.0 (`E:\Pandoras Box - release 1.3.0\`): `D:\proyectos\pandora\OUTPUT\release-1.6.2\PandorasBox-1.6.2-win-x64.zip` (134,3 MB), con `notas-release-1.6.2.md` (cambios desde la 1.3.0) y el `LEEME.txt` nuevo (sin rutas fijas de `E:`; agrega dedo y Recomendados). Cambian 33 archivos, entran 2 (`lib/recomendar.js`, `docs/GUIA.md`) y el LEEME; Electron, `node_modules` y dependencias iguales que la 1.3.0. Se comparó sin fines de línea (el zip viejo tiene CRLF; los nuevos van en LF, igual que los instala el actualizador). Script fuera del repo; las carpetas de prueba están en `D:\proyectos\pandora\PAPELERA\release-1.6.2-pruebas-20261203`.
  - **Verificado del zip:** vuelto a comparar contra el repositorio, 0 diferencias; `package.json` dice 1.6.2; `koffi` está; descomprimido, su `server.js` corrió con Node contra `E:\LaunchBox` y una **copia** de `datos` (puerto 7790) y `/api/recomendados` dio las 8 filas de 20. **No se probó** `Pandora.exe` del zip (Electron) ni en otra PC.
  - **Pendiente de Wilo:** (1) abrir Pandora y dejarla abierta más de 1 minuto para que baje la 1.6.2 (o Ajustes › Biblioteca › «Buscar actualización ahora») y reiniciarla; (2) mirar Recomendados y decir si algo sigue mal (título y consola); (3) **publicar el release** `v1.6.2` en GitHub con el zip y el texto de `notas-release-1.6.2.md` (la sesión no publica releases). Con eso el plan 1.4 a 1.6 queda cerrado.
  - **Opcional, no hecho:** corregir 2D/3D desde la ficha (escribiría `datos/dimensiones.json`).
