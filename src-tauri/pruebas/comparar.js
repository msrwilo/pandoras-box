// Compara las respuestas del servidor de Node (server.js) con las del servidor de Rust, con la misma biblioteca.
// Uso: node comparar.js <url-node> <url-rust>      (por ejemplo http://127.0.0.1:7801 http://127.0.0.1:25120)
// Los dos servidores deben leer la misma carpeta de LaunchBox y tener copias iguales de `datos`.
// Se prueba con copias de `datos`, nunca con la carpeta real: los POST de la API escriben ahí.
const [A, B] = process.argv.slice(2).filter(a => !a.startsWith('--'));
// --escribir=<datos-node>,<datos-rust>: además prueba las rutas que escriben (favoritos, ajustes, LaunchBox, borrar datos)
// y compara los archivos que dejan. Escriben y borran en esas carpetas: usar solo copias de `datos`.
const escribir = (process.argv.find(a => a.startsWith('--escribir=')) || '').slice(11).split(',').filter(Boolean);
if (!A || !B) { console.error('Uso: node comparar.js <url-node> <url-rust> [--escribir=<datos-node>,<datos-rust>]'); process.exit(2); }
const fs = require('fs'), path = require('path');

const MAX_DIFS = 6;
let rutas = 0, iguales = 0;
const malas = [];

const get = async (base, ruta, opts) => {
  const r = await fetch(base + ruta, opts);
  const t = await r.text();
  let j = null; try { j = JSON.parse(t); } catch {}
  return { status: r.status, tipo: r.headers.get('content-type'), largo: r.headers.get('content-length'), cr: r.headers.get('content-range'), cache: r.headers.get('cache-control'), json: j, texto: t };
};

// Diferencias entre dos valores JSON (el orden de las llaves no cuenta; el de las listas sí).
function difs(a, b, ruta = '', out = []) {
  if (out.length >= MAX_DIFS) return out;
  if (a === b) return out;
  if (typeof a !== typeof b || a === null || b === null || typeof a !== 'object') { out.push(`${ruta}: node=${JSON.stringify(a)?.slice(0, 120)}  rust=${JSON.stringify(b)?.slice(0, 120)}`); return out; }
  if (Array.isArray(a) !== Array.isArray(b)) { out.push(`${ruta}: uno es lista y el otro no`); return out; }
  if (Array.isArray(a)) {
    if (a.length !== b.length) out.push(`${ruta}: largo node=${a.length} rust=${b.length}`);
    for (let i = 0; i < Math.min(a.length, b.length) && out.length < MAX_DIFS; i++) difs(a[i], b[i], `${ruta}[${i}${a[i]?.id ? ':' + String(a[i].id).slice(0, 8) : ''}]`, out);
    return out;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (out.length >= MAX_DIFS) break;
    if (!(k in a)) out.push(`${ruta}.${k}: solo en rust (${JSON.stringify(b[k])?.slice(0, 80)})`);
    else if (!(k in b)) out.push(`${ruta}.${k}: solo en node (${JSON.stringify(a[k])?.slice(0, 80)})`);
    else difs(a[k], b[k], `${ruta}.${k}`, out);
  }
  return out;
}

async function json(ruta, filtro = x => x) {
  rutas++;
  const [a, b] = await Promise.all([get(A, ruta), get(B, ruta)]);
  const d = [];
  if (a.status !== b.status) d.push(`estado node=${a.status} rust=${b.status}`);
  else if (a.json || b.json) d.push(...difs(filtro(a.json), filtro(b.json)));
  else if (a.texto !== b.texto) d.push('texto distinto');
  if (!d.length) iguales++; else malas.push({ ruta, d });
  return a.json;
}

async function archivo(ruta, opts, etiqueta = '') {
  rutas++;
  const [a, b] = await Promise.all([get(A, ruta, opts), get(B, ruta, opts)]);
  const d = [];
  // Sin cuerpo, Node no manda Content-Length y Rust manda 0: es lo mismo.
  if (a.texto === '' && b.texto === '' && opts?.method !== 'HEAD') { a.largo = b.largo = null; }
  for (const k of ['status', 'tipo', 'largo', 'cr', 'cache']) if (a[k] !== b[k]) d.push(`${k}: node=${a[k]} rust=${b[k]}`);
  if (a.texto !== b.texto) d.push('contenido distinto');
  if (!d.length) iguales++; else malas.push({ ruta: etiqueta + ruta, d });
}

const sinRecs = j => { if (j && typeof j === 'object') { const { recs, ...resto } = j; return resto; } return j; };
const sinDataDir = j => { if (j && typeof j === 'object') { const { dataDir, ...resto } = j; return resto; } return j; };

async function post(base, ruta, cuerpo, cabeceras = { 'X-Pandora': '1' }) {
  const r = await fetch(base + ruta, { method: 'POST', headers: cabeceras, body: typeof cuerpo === 'string' ? cuerpo : JSON.stringify(cuerpo) });
  const t = await r.text(); let j = null; try { j = JSON.parse(t); } catch {}
  return { status: r.status, json: j, texto: t };
}
async function igualPost(etiqueta, ruta, cuerpo, cabeceras) {
  rutas++;
  const [a, b] = await Promise.all([post(A, ruta, cuerpo, cabeceras), post(B, ruta, cuerpo, cabeceras)]);
  const d = [];
  if (a.status !== b.status) d.push(`estado node=${a.status} rust=${b.status}`);
  else if (a.json || b.json) d.push(...difs(a.json, b.json));
  if (!d.length) iguales++; else malas.push({ ruta: etiqueta, d });
}
function igualArchivos(etiqueta, nombres) {
  for (const n of nombres) {
    rutas++;
    const [pa, pb] = escribir.map(d => path.join(d, n));
    const ea = fs.existsSync(pa), eb = fs.existsSync(pb);
    if (ea !== eb) { malas.push({ ruta: `${etiqueta}: archivo ${n}`, d: [`existe node=${ea} rust=${eb}`] }); continue; }
    if (!ea) { iguales++; continue; }
    const ta = fs.readFileSync(pa, 'utf8'), tb = fs.readFileSync(pb, 'utf8');
    if (ta === tb) iguales++; else malas.push({ ruta: `${etiqueta}: archivo ${n}`, d: [`node=${JSON.stringify(ta.slice(0, 100))}`, `rust=${JSON.stringify(tb.slice(0, 100))}`] });
  }
}
async function pruebasQueEscriben(idJuego, plataforma) {
  console.log('Probando las rutas que escriben (en las copias)…');
  // Favoritos: con distintos valores verdaderos y falsos, y luego se ve en el juego
  for (const v of [true, false, 1, 0, 'x', '', null, [], {}]) await igualPost('POST /api/favorite value=' + JSON.stringify(v), '/api/favorite', { id: idJuego, value: v });
  await igualPost('POST /api/favorite sin id', '/api/favorite', { value: true });
  await igualPost('POST /api/favorite id=otro', '/api/favorite', { id: 'otro-juego', value: true });
  await igualPost('POST /api/favorite cuerpo vacío', '/api/favorite', '');
  igualArchivos('favoritos', ['favoritos.json']);
  await json('/api/games?platform=' + encodeURIComponent(plataforma));
  await json('/api/library', sinRecs);
  // Ajustes y registro
  await igualPost('POST /api/settings', '/api/settings', { tema: 'cubo', fields: { a: [1, 2, { b: null }] }, texto: 'ñandú «x»' });
  await json('/api/settings');
  igualArchivos('ajustes', ['ajustes.json']);
  await igualPost('POST /api/log', '/api/log', { msg: 'hola' });
  // La guardia de los POST
  await igualPost('POST sin X-Pandora', '/api/settings', {}, {});
  await igualPost('POST con otro origen', '/api/settings', {}, { 'X-Pandora': '1', Origin: 'http://evil.com' });
  await igualPost('POST con origen local', '/api/log', { msg: 'x' }, { 'X-Pandora': '1', Origin: 'http://localhost:1234' });
  await igualPost('POST JSON roto', '/api/settings', '{no es json', { 'X-Pandora': '1' });
  await igualPost('POST ruta que no existe', '/api/nada', {});
  // Elegir LaunchBox
  await igualPost('POST /api/setup carpeta mala', '/api/setup', { path: 'C:\\no\\existe' });
  await igualPost('POST /api/setup vacía', '/api/setup', {});
  await igualPost('POST /api/setup con comillas', '/api/setup', { path: '"E:\\LaunchBox"' });
  igualArchivos('config', ['config.json']);
  await json('/api/reload');
  await json('/api/library', sinRecs);
  // Borrar datos
  await igualPost('POST /api/reset', '/api/reset', { what: ['favoritos', 'estadisticas', 'ajustes', 'carpeta', 'nada'] });
  igualArchivos('tras borrar', ['favoritos.json', 'estadisticas.json', 'ajustes.json', 'config.json']);
  await json('/api/recent');
  await json('/api/library', sinRecs);
}

(async () => {
  console.log('Comparando', A, '(node) con', B, '(rust)\n');

  // Biblioteca
  const lib = await json('/api/library', sinRecs);
  await json('/api/setup', sinDataDir);
  await json('/api/settings');
  await json('/api/marcas');
  await json('/api/soundpacks');
  await json('/api/recent');
  await json('/api/devlogos');
  await json('/api/devlogos?name=Capcom');
  await json('/api/nada');
  await json('/api/games');
  await json('/api/games?platform=NoExiste');
  await json('/api/games?mode=NoExiste');
  await json('/api/games?mode=recent');

  // Juegos: todos, por plataforma y por colección
  const todos = await json('/api/games?mode=all');
  const plats = lib.categories.flatMap(c => c.platforms.map(p => p.name));
  for (const n of plats) await json('/api/games?platform=' + encodeURIComponent(n));
  const colecciones = [...lib.modes, ...lib.genres, ...lib.developersAll, ...lib.seriesAll].map(c => c.id);
  for (const id of colecciones) await json('/api/games?mode=' + encodeURIComponent(id));

  // Al azar (no se pueden comparar los juegos, solo la forma): todos traen video y no se repiten
  for (const [ruta, tope] of [['/api/random?n=40', 40], ['/api/random', 30], ['/api/random?n=500', 100], ['/api/random?n=-3', 0]]) {
    rutas++;
    const [a, b] = await Promise.all([get(A, ruta), get(B, ruta)]);
    const ok = x => x.json && x.json.games.length <= tope && (tope === 0 || x.json.games.length > 0) && x.json.games.every(g => g.media?.video) && new Set(x.json.games.map(g => g.id)).size === x.json.games.length;
    if (ok(a) && ok(b) && a.json.games.length === b.json.games.length) iguales++; else malas.push({ ruta, d: [`node=${a.json?.games?.length} rust=${b.json?.games?.length}`] });
  }
  // Música al azar: que haya o no haya pista en cada caso
  for (const ruta of [...plats.map(n => '/api/music?platform=' + encodeURIComponent(n)), ...lib.categories.map(c => '/api/music?category=' + c.name), '/api/music']) {
    rutas++;
    const [a, b] = await Promise.all([get(A, ruta), get(B, ruta)]);
    if (!!a.json?.url === !!b.json?.url) iguales++; else malas.push({ ruta, d: [`node=${a.json?.url} rust=${b.json?.url}`] });
  }

  // Archivos: la interfaz, los medios de LaunchBox, los logos y las marcas
  for (const f of ['/', '/index.html', '/app.js', '/core.js', '/sound.js', '/pandora.svg', '/nada.png', '/themes', '/themes/cubo/theme.css', '/vendor/pdfjs/pdf.min.mjs'])
    await archivo(f);
  const urls = new Set();
  const recoge = o => { if (typeof o === 'string') { if (o.startsWith('/m/')) urls.add(o); } else if (o && typeof o === 'object') Object.values(o).forEach(recoge); };
  recoge(todos.games.map(g => g.media)); recoge(lib.categories);
  const lista = [...urls];
  // Una muestra repartida por toda la lista (y los primeros de cada tipo de archivo).
  const muestra = lista.filter((_, i) => i % Math.max(1, Math.floor(lista.length / 400)) === 0);
  for (const u of muestra) await archivo(u, { method: 'HEAD' }, 'HEAD ');
  const pequenos = muestra.filter(u => /\.(png|jpe?g|webp|svg)(\?|$)/i.test(u)).slice(0, 25);
  for (const u of pequenos) await archivo(u);
  for (const u of muestra.filter(u => /\.(mp4|webm|mp3|ogg)$/i.test(u)).slice(0, 12)) {
    await archivo(u, { headers: { Range: 'bytes=0-99' } }, 'RANGO 0-99 ');
    await archivo(u, { headers: { Range: 'bytes=100-' } }, 'RANGO 100- ');
    await archivo(u, { headers: { Range: 'bytes=-50' } }, 'RANGO -50 ');
    await archivo(u, { headers: { Range: 'bytes=99999999999-' } }, 'RANGO fuera ');
  }
  for (const u of ['/m/../config.json', '/m/..%2F..%2Fconfig.json', '/m/..%5C..%5Cx', '/m/C:/Windows/win.ini', '/m/', '/m/Data', '/m/%ZZ', '/dl/../ajustes.json', '/mk/../ajustes.json', '/m/Data/Platforms.xml'])
    await archivo(u, { method: 'GET' }, 'SEGURIDAD ');
  const logos = [...JSON.stringify(lib.developers)].length && lib.developers.map(d => d.logo).filter(Boolean).slice(0, 20);
  for (const u of logos) await archivo(u);

  if (escribir.length === 2) await pruebasQueEscriben(todos.games[0].id, plats[0]);

  console.log(`${iguales} de ${rutas} pruebas iguales.`);
  if (malas.length) {
    console.log(`\n${malas.length} con diferencias:`);
    for (const m of malas.slice(0, 40)) { console.log('\n  ' + m.ruta.slice(0, 150)); for (const x of m.d) console.log('     ' + x); }
    if (malas.length > 40) console.log(`\n  … y ${malas.length - 40} más`);
  }
  process.exit(malas.length ? 1 : 0);
})().catch(e => { console.error(e); process.exit(2); });
