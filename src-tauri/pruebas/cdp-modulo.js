// Evalúa una expresión DENTRO de app.js (que es un módulo y no se ve desde fuera): pone un punto de parada en una
// línea que corre cada cuadro, evalúa ahí y sigue. Uso: node cdp-modulo.js <puerto> <línea de app.js> "<expresión>"
const [port, linea, expr] = process.argv.slice(2);
(async () => {
  const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const ws = new WebSocket(pages.find(p => p.type === 'page').webSocketDebuggerUrl);
  let id = 0; const esperas = {};
  const enviar = (method, params = {}) => new Promise(r => { const i = ++id; esperas[i] = r; ws.send(JSON.stringify({ id: i, method, params })); });
  ws.onmessage = async m => {
    const d = JSON.parse(m.data);
    if (d.id && esperas[d.id]) { esperas[d.id](d); delete esperas[d.id]; return; }
    if (d.method === 'Debugger.paused') {
      const r = await enviar('Debugger.evaluateOnCallFrame', { callFrameId: d.params.callFrames[0].callFrameId, expression: `window.__r = (${expr})`, returnByValue: true });
      await enviar('Debugger.removeBreakpoint', { breakpointId: bp });
      await enviar('Debugger.resume');
      const v = await enviar('Runtime.evaluate', { expression: 'Promise.resolve(window.__r)', awaitPromise: true, returnByValue: true });
      console.log(JSON.stringify(v.result.result.value ?? r.result));
      ws.close();
    }
  };
  let bp;
  ws.onopen = async () => {
    await enviar('Debugger.enable');
    bp = (await enviar('Debugger.setBreakpointByUrl', { lineNumber: +linea - 1, urlRegex: 'app\\.js$' })).result.breakpointId;
  };
})();
