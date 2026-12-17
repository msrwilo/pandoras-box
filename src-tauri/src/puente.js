// Puente window.pandora: lo mismo que exponía preload.js en Electron, ahora sobre Tauri.
// Se inyecta antes de que cargue la interfaz (initialization_script).
(function () {
  if (window.pandora) return;
  const T = () => window.__TAURI_INTERNALS__;
  const inv = (cmd, args) => T().invoke(cmd, args || {});
  const on = (event, fn) => inv('plugin:event|listen', {
    event, target: { kind: 'Any' }, handler: T().transformCallback(e => fn(e.payload)),
  });
  window.pandora = {
    app: true,
    quit: () => inv('salir'),
    onFront: fn => on('front', v => fn(!!v)),
    pickFolder: () => inv('elegir_carpeta'),
    // Actualización automática (etapa 7).
    onActualizacion: fn => on('actualizacion', fn),
    buscarActualizacion: () => inv('buscar_actualizacion'),
    reiniciarParaActualizar: () => inv('reiniciar_para_actualizar'),
    version: () => inv('version'),
  };
  // Errores de la pantalla al registro (datos/registro.txt), como hacía main.js con la consola de Electron.
  const avisar = m => { try { fetch('/api/log', { method: 'POST', headers: { 'X-Pandora': '1' }, body: JSON.stringify({ msg: 'Pantalla (error): ' + String(m).slice(0, 300) }) }); } catch {} };
  window.addEventListener('error', e => avisar(`${e.message} — ${String(e.filename || '').split('/').pop()}:${e.lineno}`));
  window.addEventListener('unhandledrejection', e => avisar(e.reason && e.reason.message || e.reason));
})();
