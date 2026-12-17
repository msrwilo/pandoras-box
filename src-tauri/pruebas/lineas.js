// Compara la línea de comandos que arman Node (lib/launch.js) y Rust para cada juego y cada aplicación adicional,
// sin abrir nada. Uso (desde la raíz del repositorio):
//   1) Rust:  PANDORA_EN_SECO=1 PANDORA_SIN_VENTANA=1 PANDORA_DATA=<copia de datos> pandora.exe   (anota el puerto del registro)
//   2) node src-tauri/pruebas/lineas.js <puerto de Rust> <copia de datos para Node>
// Node se levanta aquí mismo con el lanzador envuelto para que `launch` devuelva lo que armaría.
'use strict';
const path = require('path');
const [puertoRust, datosNode] = process.argv.slice(2);
process.env.PANDORA_DATA = path.resolve(datosNode);
const raiz = path.resolve(__dirname, '..', '..');
const ruta = require.resolve(path.join(raiz, 'lib', 'launch.js'));
const real = require(ruta);
require.cache[ruta].exports = opts => { const l = real(opts); return { ...l, launch: (g, app) => { const c = l.build(g, app); return c.error ? c : { dry: c }; } }; };
const srv = require(path.join(raiz, 'server.js'));

const pedir = async (puerto, ruta, cuerpo) => {
  const r = await fetch(`http://127.0.0.1:${puerto}${ruta}`, cuerpo ? { method: 'POST', headers: { 'X-Pandora': '1', 'Content-Type': 'application/json' }, body: JSON.stringify(cuerpo) } : {});
  return r.json();
};

(async () => {
  const puertoNode = await srv.start(0);
  await new Promise(r => setTimeout(r, 1500));
  const { games } = await pedir(puertoNode, '/api/games?mode=all');
  const casos = [];
  for (const g of games) { casos.push({ id: g.id }); for (const a of g.apps || []) casos.push({ id: g.id, app: a.id }); }
  let iguales = 0; const distintos = []; const tipos = {};
  for (const c of casos) {
    const [n, r] = await Promise.all([pedir(puertoNode, '/api/launch', c), pedir(puertoRust, '/api/launch', c)]);
    const k = n.dry ? n.dry.kind : 'error'; tipos[k] = (tipos[k] || 0) + 1;
    if (JSON.stringify(n) === JSON.stringify(r)) iguales++; else distintos.push({ c, n, r });
  }
  console.log(`Casos: ${casos.length} · iguales: ${iguales} · distintos: ${distintos.length} · por tipo: ${JSON.stringify(tipos)}`);
  for (const d of distintos.slice(0, 15)) console.log(JSON.stringify(d, null, 1));
  process.exit(0);
})();
