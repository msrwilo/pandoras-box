// Compara los recomendados de Node y de Rust con la misma biblioteca y varios historiales inventados (sin tocar los datos
// de nadie: todo se escribe en carpetas de trabajo). Uso, desde la raíz del repositorio:
//   node src-tauri/pruebas/recs.js <pandora.exe de Rust> <carpeta de LaunchBox> <carpeta de trabajo>
// Cada caso levanta los dos servidores con su propia carpeta `datos`, fija la hora de hoy (PANDORA_AHORA) y compara
// /api/recomendados, /api/recomendados?resumen=1 y el campo `recs` de /api/library.
'use strict';
const fs = require('fs');
const path = require('path');
const { spawn, execFileSync } = require('child_process');
const [exe, lb, trabajo] = process.argv.slice(2);
const raiz = path.resolve(__dirname, '..', '..');
const AHORA = Date.UTC(2026, 11, 17, 18, 0, 0);
const dormir = ms => new Promise(r => setTimeout(r, ms));

function azar(semilla) { let a = semilla >>> 0; return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
const fecha = ms => new Date(ms).toISOString();

async function levantar(carpeta, quien, puerto) {
  fs.mkdirSync(carpeta, { recursive: true });
  const env = { ...process.env, PANDORA_DATA: carpeta, LB_PATH: lb, PANDORA_AHORA: String(AHORA), PORT: String(puerto) };
  const hijo = quien === 'node'
    ? spawn('node', ['-r', path.join(__dirname, 'ahora.js'), 'server.js'], { cwd: raiz, env, stdio: 'ignore' })
    : spawn(exe, [], { env: { ...env, PANDORA_SIN_VENTANA: '1' }, stdio: 'ignore' });
  for (let i = 0; i < 120; i++) {
    await dormir(500);
    if (quien === 'node') { try { await fetch(`http://127.0.0.1:${puerto}/api/status`); return { hijo, base: `http://127.0.0.1:${puerto}` }; } catch {} }
    else {
      try { const m = /lista en http:\/\/127\.0\.0\.1:(\d+)/.exec(fs.readFileSync(path.join(carpeta, 'registro.txt'), 'latin1')); if (m) return { hijo, base: `http://127.0.0.1:${m[1]}` }; } catch {}
    }
  }
  throw new Error('no arrancó ' + quien);
}
const parar = h => { try { execFileSync('taskkill', ['/PID', String(h.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} };
const json = async url => (await fetch(url)).json();

async function caso(nombre, escribir) {
  const carpetas = { node: path.join(trabajo, nombre, 'node'), rust: path.join(trabajo, nombre, 'rust') };
  for (const c of Object.values(carpetas)) {
    fs.rmSync(c, { recursive: true, force: true }); fs.mkdirSync(c, { recursive: true });
    fs.writeFileSync(path.join(c, 'ajustes.json'), JSON.stringify({ devLogos: false }));
    escribir(c);
  }
  const n = await levantar(carpetas.node, 'node', 7810);
  const r = await levantar(carpetas.rust, 'rust', 0);
  try {
    await dormir(1500);
    const [rn, rr] = [await json(n.base + '/api/recomendados'), await json(r.base + '/api/recomendados')];
    const [sn, sr] = [await json(n.base + '/api/recomendados?resumen=1'), await json(r.base + '/api/recomendados?resumen=1')];
    const [ln, lr] = [(await json(n.base + '/api/library')).recs, (await json(r.base + '/api/library')).recs];
    const a = JSON.stringify(rn), b = JSON.stringify(rr);
    const iguales = a === b && JSON.stringify(sn) === JSON.stringify(sr) && JSON.stringify(ln) === JSON.stringify(lr) && JSON.stringify(sn.filas) === JSON.stringify(ln);
    console.log(`${iguales ? 'IGUAL ' : 'DISTINTO'} ${nombre}: filas ${rn.filas.map(f => f.id + ':' + f.juegos.length).join(' ')}`);
    if (!iguales) {
      console.log('  detalle: filas', a === b, '· resumen', JSON.stringify(sn) === JSON.stringify(sr), '· library', JSON.stringify(ln) === JSON.stringify(lr), '· resumen=library de Node', JSON.stringify(sn.filas) === JSON.stringify(ln));
      if (a !== b) { let i = 0; while (a[i] === b[i]) i++; console.log('  primera diferencia:', a.slice(Math.max(0, i - 80), i + 120), '\n                  vs:', b.slice(Math.max(0, i - 80), i + 120)); }
      for (let i = 0; i < Math.max(rn.filas.length, rr.filas.length); i++) {
        const fn = rn.filas[i], fr = rr.filas[i];
        if (JSON.stringify(fn) !== JSON.stringify(fr)) {
          console.log('  fila', i, fn?.id, fr?.id, fn?.titulo, '|', fr?.titulo);
          const idn = (fn?.juegos || []).map(g => g.title), idr = (fr?.juegos || []).map(g => g.title);
          console.log('   node:', idn.join(' | ')); console.log('   rust:', idr.join(' | '));
        }
      }
    }
    return { iguales, juegos: (await json(n.base + '/api/games?mode=all')).games, series: (await json(n.base + '/api/library')).seriesAll };
  } finally { parar(n.hijo); parar(r.hijo); await dormir(500); }
}

(async () => {
  let todos = true;
  const base = await caso('01-sin-historial', () => {});
  todos &&= base.iguales;
  const ids = base.juegos.map(g => g.id), instalados = base.juegos;
  const rnd = azar(12345);
  const elegir = n => { const s = new Set(); while (s.size < n) s.add(ids[Math.floor(rnd() * ids.length)]); return [...s]; };
  const dia = () => AHORA - Math.floor(rnd() * 700 * 86400000);
  const historial = (n, conHora) => {
    const st = {};
    for (const id of elegir(n)) {
      const t = dia(), k = rnd();
      st[id] = { plays: 1 + Math.floor(rnd() * 12), seconds: Math.floor(rnd() * 3 * 3600), last: fecha(t).slice(0, 10) };
      if (conHora && k < 0.7) st[id].lastAt = fecha(t);
      if (k > 0.93) { delete st[id].last; st[id].lastAt = fecha(t); }
      if (k < 0.03) delete st[id].seconds;
    }
    return st;
  };
  const escribir = (c, o) => { for (const [k, v] of Object.entries(o)) fs.writeFileSync(path.join(c, k + '.json'), JSON.stringify(v)); };
  const sts = {
    liviano: historial(15, true),
    pesado: historial(400, true),
    medio: historial(60, false),
  };
  const favs = Object.fromEntries(elegir(25).map((id, i) => [id, i % 5 !== 0]));
  for (const s of base.series.slice(0, 6)) favs[s.id] = true;
  favs[ids[3]] = false;
  const excep = {}; for (const id of elegir(30)) excep[id] = rnd() < 0.5 ? '2d' : '3d';
  for (const g of elegir(10).map(id => instalados.find(x => x.id === id))) excep['t:' + g.title.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim()] = '3d';
  for (const [nombre, o] of [
    ['02-historial-corto', { estadisticas: sts.liviano }],
    ['03-historial-largo', { estadisticas: sts.pesado }],
    ['04-solo-favoritos', { favoritos: favs }],
    ['05-historial-y-favoritos', { estadisticas: sts.medio, favoritos: favs }],
    ['06-con-excepciones-de-dimension', { estadisticas: sts.pesado, favoritos: favs, dimensiones: excep }],
  ]) todos &&= (await caso(nombre, c => escribir(c, o))).iguales;
  console.log(todos ? 'TODO IGUAL' : 'HAY DIFERENCIAS');
  process.exit(todos ? 0 : 1);
})();
