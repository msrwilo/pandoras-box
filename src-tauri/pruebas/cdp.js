// Evalúa una expresión en la página de Pandora por CDP. Uso: node cdp.js <puerto> "<expresión>"
const [port, expr] = process.argv.slice(2);
(async () => {
  const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const pg = pages.find(p => p.type === 'page');
  const ws = new WebSocket(pg.webSocketDebuggerUrl);
  ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: expr, awaitPromise: true, returnByValue: true } }));
  ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id === 1) { console.log(JSON.stringify(d.result.result.value ?? d.result)); ws.close(); } };
})();
