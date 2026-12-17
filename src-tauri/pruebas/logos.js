// Compara la búsqueda de logos de Node y de Rust (usa internet: Wikidata y Wikipedia). Uso, desde la raíz del repositorio:
//   node src-tauri/pruebas/logos.js <pandora.exe de Rust> <carpeta de LaunchBox> <carpeta de trabajo> "Capcom" "Sega" ...
// Cada lado empieza con una carpeta `datos` vacía, pide «buscar» de cada nombre por /api/devlogo y, al terminar la cola,
// compara los archivos de logos/desarrolladoras (nombre, tamaño) y el origen de cada uno.
'use strict';
const fs = require('fs');
const path = require('path');
const { spawn, execFileSync } = require('child_process');
const [exe, lb, trabajo, ...nombres] = process.argv.slice(2);
const raiz = path.resolve(__dirname, '..', '..');
const dormir = ms => new Promise(r => setTimeout(r, ms));
const parar = h => { try { execFileSync('taskkill', ['/PID', String(h.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} };

async function lado(quien, puerto) {
  const carpeta = path.join(trabajo, quien);
  fs.rmSync(carpeta, { recursive: true, force: true }); fs.mkdirSync(carpeta, { recursive: true });
  fs.writeFileSync(path.join(carpeta, 'ajustes.json'), JSON.stringify({ devLogos: false }));
  const env = { ...process.env, PANDORA_DATA: carpeta, LB_PATH: lb, PORT: String(puerto) };
  const hijo = quien === 'node' ? spawn('node', ['server.js'], { cwd: raiz, env, stdio: 'ignore' }) : spawn(exe, [], { env: { ...env, PANDORA_SIN_VENTANA: '1' }, stdio: 'ignore' });
  try {
    let base = null;
    for (let i = 0; i < 120 && !base; i++) {
      await dormir(500);
      if (quien === 'node') { try { await fetch(`http://127.0.0.1:${puerto}/api/status`); base = `http://127.0.0.1:${puerto}`; } catch {} }
      else { try { const m = /lista en http:\/\/127\.0\.0\.1:(\d+)/.exec(fs.readFileSync(path.join(carpeta, 'registro.txt'), 'latin1')); if (m) base = `http://127.0.0.1:${m[1]}`; } catch {} }
    }
    if (!base) throw new Error('no arrancó ' + quien);
    const lib = await (await fetch(base + '/api/library')).json();
    const existentes = new Set(lib.developersAll.map(d => d.label));
    const usar = nombres.filter(n => existentes.has(n));
    for (const n of usar) await fetch(base + '/api/devlogo', { method: 'POST', body: JSON.stringify({ name: n, action: 'buscar' }), headers: { 'X-Pandora': '1' } });
    for (let i = 0; i < 300; i++) { await dormir(1000); const r = await (await fetch(base + '/api/devlogos?name=')).json(); if (!r.pending) break; }
    const dir = path.join(carpeta, 'logos', 'desarrolladoras');
    const archivos = fs.existsSync(dir) ? fs.readdirSync(dir).sort().map(f => f === 'origen.json' ? f : `${f}:${fs.statSync(path.join(dir, f)).size}`) : [];
    const origen = fs.existsSync(path.join(dir, 'origen.json')) ? JSON.parse(fs.readFileSync(path.join(dir, 'origen.json'), 'utf8')) : {};
    return { usar, archivos, origen };
  } finally { parar(hijo); }
}

(async () => {
  const n = await lado('node', 3991), r = await lado('rust', 3992);
  console.log('nombres usados:', r.usar.join(', '));
  console.log('node:', JSON.stringify(n.archivos)); console.log('rust:', JSON.stringify(r.archivos));
  const igual = JSON.stringify(n.archivos) === JSON.stringify(r.archivos) && JSON.stringify(n.origen) === JSON.stringify(r.origen);
  if (!igual) { console.log('origen node:', JSON.stringify(n.origen)); console.log('origen rust:', JSON.stringify(r.origen)); }
  console.log(igual ? 'IGUAL' : 'DISTINTO'); process.exit(igual ? 0 : 1);
})();
