// Captura el inicio de cada tema en la versión de Electron y en la de Rust, con las mismas condiciones, para compararlas
// lado a lado (pruebas/temas.py). Uso, desde la raíz del repositorio:
//   node src-tauri/pruebas/temas.js <Pandora.exe de Electron> <pandora.exe de Rust> <LaunchBox> <datos de origen> <carpeta de trabajo>
// - Cada versión trabaja con su propia COPIA de ajustes, favoritos, estadísticas, logos y marcas (nunca con los datos reales),
//   con la actualización automática y la búsqueda de logos apagadas.
// - Misma ventana (1920 × 1080), mismo azar (Math.random con semilla), misma hora (Date fija) y las mismas respuestas de
//   /api/random (las que recibió Electron se repiten en Rust). Antes de capturar se detienen animaciones, videos y dibujos.
'use strict';
const fs = require('fs');
const path = require('path');
const { spawn, execFileSync } = require('child_process');
const [electron, rust, lb, origen, trabajo] = process.argv.slice(2);
const raiz = path.resolve(__dirname, '..', '..');
const dormir = ms => new Promise(r => setTimeout(r, ms));
const TEMAS = fs.readdirSync(path.join(raiz, 'public', 'themes')).filter(t => !t.includes('.')).sort();
const solo = process.env.TEMAS ? process.env.TEMAS.split(',') : null;
const grabado = {}; // /api/random?… → cuerpo (lo que recibió Electron)

// Lo que se inyecta en la página antes de que cargue: azar con semilla y hora fija.
const PREVIO = `(() => {
  let a = 12345; Math.random = () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const R = Date, fijo = R.UTC(2026, 11, 17, 18, 0, 0), dif = fijo - R.now();
  class D extends R { constructor(...x) { if (x.length) super(...x); else super(R.now() + dif); } static now() { return R.now() + dif; } }
  window.Date = D;
})();`;
// Detener todo lo que se mueve.
const CONGELAR = `(async () => {
  for (const v of document.querySelectorAll('video')) { try { v.pause(); v.currentTime = Math.min(2, (v.duration || 2) / 2); } catch {} }
  for (const an of document.getAnimations()) { try { an.pause(); an.currentTime = 0; } catch {} }
  window.requestAnimationFrame = () => 0;
  await new Promise(r => setTimeout(r, 800));
  return document.body.className;
})()`;

function copiarDatos(dest) {
  fs.rmSync(dest, { recursive: true, force: true });
  fs.mkdirSync(dest, { recursive: true });
  for (const f of ['favoritos.json', 'estadisticas.json', 'dimensiones.json']) if (fs.existsSync(path.join(origen, f))) fs.copyFileSync(path.join(origen, f), path.join(dest, f));
  for (const d of ['logos', 'marcas']) if (fs.existsSync(path.join(origen, d))) fs.cpSync(path.join(origen, d), path.join(dest, d), { recursive: true });
  let aj = {}; try { aj = JSON.parse(fs.readFileSync(path.join(origen, 'ajustes.json'), 'utf8')); } catch {}
  Object.assign(aj, { autoUpdate: false, devLogos: false, themeRandom: false, shelfLayout: 'tema', detailLayout: 'tema' });
  fs.writeFileSync(path.join(dest, 'ajustes.json'), JSON.stringify(aj, null, 2));
}

class Cdp {
  static async abrir(puerto) {
    for (let i = 0; i < 120; i++) {
      // WebView2 abre primero about:blank y luego cambia de página (y de destino del depurador): se espera a la buena.
      try {
        const p = (await (await fetch(`http://127.0.0.1:${puerto}/json`)).json()).find(x => x.type === 'page' && /^http:\/\/127/.test(x.url));
        if (p) {
          const c = new Cdp(p.webSocketDebuggerUrl);
          const r = await Promise.race([c.evaluar('document.readyState + " " + location.href'), dormir(3000).then(() => '')]);
          if (/^complete http:\/\/127/.test(r || '')) return c;
          try { c.ws.close(); } catch {}
        }
      } catch {}
      await dormir(500);
    }
    throw new Error('sin depurador en ' + puerto);
  }
  constructor(url) {
    this.id = 0; this.esperan = new Map(); this.oyentes = [];
    this.ws = new WebSocket(url);
    this.listo = new Promise(r => { this.ws.onopen = r; });
    this.ws.onmessage = m => {
      const d = JSON.parse(m.data);
      if (d.id && this.esperan.has(d.id)) { const [ok, ko] = this.esperan.get(d.id); this.esperan.delete(d.id); d.error ? ko(new Error(d.error.message)) : ok(d.result); }
      else if (d.method) for (const f of this.oyentes) f(d);
    };
  }
  async mandar(method, params = {}) { await this.listo; const id = ++this.id; this.ws.send(JSON.stringify({ id, method, params })); return new Promise((ok, ko) => this.esperan.set(id, [ok, ko])); }
  async evaluar(expression) { const r = await this.mandar('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); return r.result.value; }
}

async function lado(quien, exe, puerto) {
  const datos = path.join(trabajo, 'datos-' + quien);
  copiarDatos(datos);
  const env = { ...process.env, PANDORA_DATA: datos, LB_PATH: lb };
  const hijo = quien === 'electron'
    ? spawn(exe, [`--remote-debugging-port=${puerto}`], { env, stdio: 'ignore' })
    : spawn(exe, [], { env: { ...env, PANDORA_DEPURAR: String(puerto) }, stdio: 'ignore' });
  const salida = path.join(trabajo, quien);
  fs.mkdirSync(salida, { recursive: true });
  try {
    const c = await Cdp.abrir(puerto);
    await c.mandar('Page.enable');
    await c.mandar('Page.addScriptToEvaluateOnNewDocument', { source: PREVIO });
    await c.mandar('Emulation.setDeviceMetricsOverride', { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false });
    // /api/random: Electron graba lo que recibe; Rust recibe lo mismo.
    await c.mandar('Fetch.enable', { patterns: [{ urlPattern: '*/api/random*', requestStage: 'Response' }] });
    c.oyentes.push(async d => {
      if (d.method !== 'Fetch.requestPaused') return;
      const clave = new URL(d.params.request.url).search;
      try {
        if (quien === 'electron') {
          const r = await c.mandar('Fetch.getResponseBody', { requestId: d.params.requestId });
          grabado[clave] = r.base64Encoded ? r.body : Buffer.from(r.body).toString('base64');
          await c.mandar('Fetch.continueRequest', { requestId: d.params.requestId });
        } else if (grabado[clave]) {
          await c.mandar('Fetch.fulfillRequest', { requestId: d.params.requestId, responseCode: 200, responseHeaders: [{ name: 'Content-Type', value: 'application/json; charset=utf-8' }], body: grabado[clave] });
        } else {
          console.log(`  (rust) /api/random${clave} no se grabó en Electron`);
          await c.mandar('Fetch.continueRequest', { requestId: d.params.requestId });
        }
      } catch {}
    });
    for (const tema of solo || TEMAS) {
      const cambio = `(async () => { const s = await (await fetch('/api/settings')).json(); s.theme = ${JSON.stringify(tema)}; s.themeRandom = false; s.shelfLayout = 'tema'; s.detailLayout = 'tema';
        const r = await fetch('/api/settings', { method: 'POST', headers: { 'X-Pandora': '1' }, body: JSON.stringify(s) }); return r.status; })()`;
      const st = await c.evaluar(cambio);
      if (process.env.DEPURA) console.log('  ', JSON.stringify(await c.mandar('Runtime.evaluate', { expression: 'location.href + document.body.className', returnByValue: true })));
      await c.mandar('Page.reload', { ignoreCache: true });
      await dormir(9000);
      const clase = await c.evaluar(CONGELAR);
      const png = await c.mandar('Page.captureScreenshot', { format: 'png' });
      fs.writeFileSync(path.join(salida, tema + '.png'), Buffer.from(png.data, 'base64'));
      console.log(`${quien} ${tema}: ajustes ${st}, clase «${String(clase).slice(0, 60)}»`);
    }
  } finally {
    try { execFileSync('taskkill', ['/PID', String(hijo.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {}
    await dormir(1500);
  }
}

(async () => {
  fs.mkdirSync(trabajo, { recursive: true });
  if (process.env.LADO !== 'rust') await lado('electron', electron, 9401);
  fs.writeFileSync(path.join(trabajo, 'random-grabado.json'), JSON.stringify(Object.keys(grabado)));
  if (process.env.LADO !== 'electron') await lado('rust', rust, 9402);
  console.log('Listo. Compara con: python src-tauri/pruebas/temas.py ' + trabajo);
})().catch(e => { console.error(e); process.exit(1); });
