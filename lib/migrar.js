// Mudanza automática de la versión de Electron a la de Rust (Tauri), sin que la persona descargue nada.
//
// Cómo funciona:
//  1. Revisar (junto con la actualización normal, cuando la app ya está al día): si el último release publicado en GitHub
//     (no los de prueba) trae `pandora.exe`, lo baja a datos/actualizacion/rust y lo verifica (tamaño, sha256 de GitHub y que
//     sea un programa de Windows). Antes revisa que Windows tenga WebView2 (Windows 11 ya lo trae); si no, no se muda.
//  2. Al reiniciar, antes de abrir nada: copia la pantalla (public) y la guía junto a Pandora.exe, renombra el Pandora.exe de
//     Electron a Pandora.exe.anterior, pone el de Rust en su lugar y lo abre. La carpeta datos es la misma para las dos.
//  3. Electron se queda vigilando sin ventana. Si el de Rust muestra la pantalla, Electron termina (y Rust, en su siguiente
//     arranque, manda los archivos de Electron a datos/actualizacion/papelera). Si Rust se cierra antes de mostrarla, regresa
//     a Electron y no vuelve a intentar esa versión. Si Rust se queda colgado, Rust mismo regresa a Electron al abrirlo otra vez.
//
// Nunca toca LaunchBox ni lo que hay en datos (favoritos, ajustes, estadísticas, logos, marcas).
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync, spawn } = require('child_process');

const REPO = 'msrwilo/pandoras-box';
const API = `https://api.github.com/repos/${REPO}`;
const PROGRAMA = 'pandora.exe';
const WEBVIEW2 = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

// ¿Tiene Windows el WebView2 que usa la versión de Rust? Devuelve su versión o null.
function versionWebView2() {
  const claves = [
    `HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\${WEBVIEW2}`,
    `HKLM\\SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${WEBVIEW2}`,
    `HKCU\\Software\\Microsoft\\EdgeUpdate\\Clients\\${WEBVIEW2}`,
  ];
  for (const k of claves) {
    try {
      const o = execFileSync('reg', ['query', k, '/v', 'pv'], { encoding: 'utf8', windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] });
      const m = /pv\s+REG_SZ\s+([\d.]+)/.exec(o);
      if (m && m[1] !== '0.0.0.0') return m[1];
    } catch {}
  }
  return null;
}

function crear({ exeDir, appDir, dataDir, log = () => {}, empaquetada = true, exe = process.execPath, webview2 = versionWebView2 }) {
  const base = path.join(dataDir, 'actualizacion');
  const ESTADO = path.join(base, 'estado.json');
  const RUST = path.join(base, 'rust');
  const RESP = path.join(base, 'respaldo');
  const PAPELERA = path.join(base, 'papelera');
  const ANTERIOR = exe + '.anterior';
  const FALLIDA = exe + '.fallida';

  const leer = (f, d) => { try { return JSON.parse(fs.readFileSync(f, 'utf8')); } catch { return d; } };
  const escribir = (f, v) => { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, JSON.stringify(v, null, 2)); };
  const estado = () => leer(ESTADO, {});
  const sha256 = buf => crypto.createHash('sha256').update(buf).digest('hex');
  const marca = () => new Date().toISOString().replace(/[:.]/g, '-');
  // Mover sin borrar; si el destino está en otra unidad, copiar y luego quitar el original.
  const mover = (de, a) => {
    fs.mkdirSync(path.dirname(a), { recursive: true });
    try { fs.renameSync(de, a); } catch { fs.cpSync(de, a, { recursive: true }); fs.rmSync(de, { recursive: true, force: true }); }
  };
  const pendiente = () => fs.existsSync(path.join(RUST, 'manifiesto.json')) && fs.existsSync(path.join(RUST, PROGRAMA));

  async function pedir(url, tipo) {
    const r = await fetch(url, {
      headers: { 'User-Agent': 'PandorasBox-actualizador', Accept: tipo === 'json' ? 'application/vnd.github+json' : 'application/octet-stream' },
      signal: AbortSignal.timeout(tipo === 'json' ? 30000 : 300000),
    });
    if (!r.ok) { const e = new Error(`GitHub respondió ${r.status}`); e.status = r.status; throw e; }
    return tipo === 'json' ? r.json() : Buffer.from(await r.arrayBuffer());
  }

  // 1. Revisar y descargar. Devuelve { estado: 'lista', … } si quedó lista para mudarse al reiniciar, o null.
  async function revisar() {
    if (!empaquetada || process.platform !== 'win32' || process.arch !== 'x64') return null;
    const st = estado();
    if (pendiente()) return { estado: 'lista', sha: st.sha || null, cambios: 1, rust: leer(path.join(RUST, 'manifiesto.json'), {}).version };
    // El último release publicado (los de prueba no cuentan). PANDORA_RELEASE=<etiqueta> solo para pruebas.
    let rel;
    try { rel = await pedir(process.env.PANDORA_RELEASE ? `${API}/releases/tags/${process.env.PANDORA_RELEASE}` : `${API}/releases/latest`, 'json'); }
    catch (e) { if (e.status === 404) return null; throw e; }
    const asset = (rel.assets || []).find(a => String(a.name).toLowerCase() === PROGRAMA);
    if (!asset) return null;
    const version = String(rel.tag_name || '').replace(/^v/, '');
    if (st.rustFallido === version) return null;
    if (!webview2()) {
      if (st.sinWebView2 !== version) { log(`Mudanza a Rust: Windows no tiene WebView2; se sigue con Electron (instala «Microsoft Edge WebView2 Runtime» para mudarte).`); escribir(ESTADO, { ...st, sinWebView2: version }); }
      return null;
    }
    const buf = await pedir(asset.browser_download_url, 'bin');
    if (asset.size && buf.length !== asset.size) throw new Error(`${PROGRAMA} llegó incompleto`);
    const suma = sha256(buf);
    const digest = String(asset.digest || '').replace(/^sha256:/, '');
    if (digest && digest.toLowerCase() !== suma) throw new Error(`${PROGRAMA} llegó dañado`);
    if (buf.length < 1e6 || buf[0] !== 0x4d || buf[1] !== 0x5a) throw new Error(`${PROGRAMA} del release no parece un programa`);
    const tmp = RUST + '.descargando';
    fs.rmSync(tmp, { recursive: true, force: true });
    fs.mkdirSync(tmp, { recursive: true });
    fs.writeFileSync(path.join(tmp, PROGRAMA), buf);
    escribir(path.join(tmp, 'manifiesto.json'), { version, sha256: suma, descargada: new Date().toISOString() });
    fs.rmSync(RUST, { recursive: true, force: true });
    fs.renameSync(tmp, RUST);
    log(`Mudanza a Rust: descargada la versión ${version} (${(buf.length / 1e6).toFixed(1)} MB). Pandora se muda al reiniciar.`);
    return { estado: 'lista', sha: st.sha || null, cambios: 1, rust: version };
  }

  // 2. Al arrancar: cambia el programa. Devuelve true si Pandora.exe ya es el de Rust (hay que abrirlo y vigilarlo).
  function alArrancar() {
    if (!pendiente()) return false;
    const man = leer(path.join(RUST, 'manifiesto.json'), {});
    const nuevo = path.join(RUST, PROGRAMA);
    if (sha256(fs.readFileSync(nuevo)) !== man.sha256) {
      log('Mudanza a Rust: el programa descargado no coincide con su huella; se descarta.');
      mover(RUST, path.join(PAPELERA, 'rust-danado-' + marca()));
      return false;
    }
    const st = estado();
    try {
      // La pantalla y la guía van junto al programa (la versión de Rust las busca ahí).
      fs.cpSync(path.join(appDir, 'public'), path.join(exeDir, 'public'), { recursive: true, force: true });
      const guia = path.join(appDir, 'docs', 'GUIA.md');
      if (fs.existsSync(guia)) { fs.mkdirSync(path.join(exeDir, 'docs'), { recursive: true }); fs.copyFileSync(guia, path.join(exeDir, 'docs', 'GUIA.md')); }
      // Si la carpeta de LaunchBox estaba en el config.json de la app, pasa a datos/config.json (el de la app se queda atrás).
      const cfgApp = leer(path.join(appDir, 'config.json'), {}), cfgUsuario = path.join(dataDir, 'config.json');
      const propio = leer(cfgUsuario, {});
      if (cfgApp.launchboxPath && !propio.launchboxPath) escribir(cfgUsuario, { ...propio, launchboxPath: cfgApp.launchboxPath });
      // Lo que necesita Rust para regresar solo a Electron si no arranca (mismo formato que su propio respaldo).
      fs.rmSync(RESP, { recursive: true, force: true });
      escribir(path.join(RESP, 'manifiesto.json'), { sha: st.sha || '', anterior: st.sha || null, cambia: [], quita: [], sinOriginal: [], archivos: st.archivos || [], programa: exe, migracion: true });
      escribir(path.join(base, 'estado-electron.json'), st);
      escribir(ESTADO, { ...st, probando: { sha: st.sha || '', intentos: 0 }, migracion: { desde: 'electron', version: man.version, sha: st.sha || '', fecha: new Date().toISOString() } });
      // El programa: el que corre se puede renombrar (no borrar).
      if (fs.existsSync(ANTERIOR)) mover(ANTERIOR, path.join(PAPELERA, 'programa-' + marca(), path.basename(ANTERIOR)));
      fs.renameSync(exe, ANTERIOR);
      try { fs.copyFileSync(nuevo, exe + '.nuevo'); fs.renameSync(exe + '.nuevo', exe); }
      catch (e) { try { fs.rmSync(exe + '.nuevo', { force: true }); } catch {} fs.renameSync(ANTERIOR, exe); throw e; }
    } catch (e) {
      log(`Mudanza a Rust: no se pudo cambiar el programa (${e.message}); se sigue con Electron.`);
      escribir(ESTADO, { ...st, rustFallido: man.version });
      try { mover(RUST, path.join(PAPELERA, 'rust-' + marca())); } catch {}
      return false;
    }
    fs.rmSync(RUST, { recursive: true, force: true });
    log(`Mudanza a Rust: Pandora.exe ahora es la versión ${man.version} en Rust; la de Electron queda como respaldo mientras arranca.`);
    return true;
  }

  // 3. Abre el de Rust y lo vigila. `bien()` cuando muestra la pantalla; `mal()` si se cierra antes.
  function vigilar(bien, mal, limite = 120000) {
    let termino = false, listo = false;
    const fin = f => { if (listo) return; listo = true; clearInterval(tic); f(); };
    let hijo;
    try { hijo = spawn(exe, [], { cwd: exeDir, detached: true, stdio: 'ignore' }); }
    catch (e) { log(`Mudanza a Rust: no abrió (${e.message}); se regresa a Electron.`); return mal(); }
    hijo.on('exit', () => { termino = true; });
    hijo.on('error', e => { log(`Mudanza a Rust: no abrió (${e.message})`); termino = true; });
    hijo.unref();
    const t0 = Date.now();
    const tic = setInterval(() => {
      if (!estado().probando) { log('Mudanza a Rust: la versión en Rust arrancó bien.'); return fin(bien); }
      if (termino) {
        return setTimeout(() => {
          if (!estado().probando) return fin(bien);
          log('Mudanza a Rust: se cerró antes de mostrar la pantalla; se regresa a Electron.');
          fin(mal);
        }, 800);
      }
      if (Date.now() - t0 > limite) { log('Mudanza a Rust: sigue sin mostrar la pantalla; si no arranca, regresará sola a Electron al abrirla otra vez.'); fin(bien); }
    }, 500);
  }

  // Regresa el programa de Electron a su lugar (lo llama Electron cuando vigila y Rust falló).
  function revertir() {
    if (!fs.existsSync(ANTERIOR)) return false;
    if (fs.existsSync(exe)) {
      if (fs.existsSync(FALLIDA)) mover(FALLIDA, path.join(PAPELERA, 'rust-fallido-' + marca(), PROGRAMA));
      fs.renameSync(exe, FALLIDA);
    }
    fs.renameSync(ANTERIOR, exe);
    limpiarFallida();
    return true;
  }

  // Al arrancar Electron: si había una mudanza a prueba, es que no funcionó (o Rust ya regresó solo). Deja todo como antes.
  function limpiarFallida() {
    const st = estado();
    if (!st.migracion) return false;
    const antes = leer(path.join(base, 'estado-electron.json'), null);
    const nuevo = { ...st, rustFallido: st.migracion.version };
    if (antes) { nuevo.sha = antes.sha; nuevo.archivos = antes.archivos; if (antes.fallida) nuevo.fallida = antes.fallida; else delete nuevo.fallida; }
    else if (st.fallida === st.migracion.sha) delete nuevo.fallida;
    delete nuevo.migracion; delete nuevo.probando;
    escribir(ESTADO, nuevo);
    const resp = leer(path.join(RESP, 'manifiesto.json'), null);
    if (resp && resp.migracion) mover(path.join(RESP, 'manifiesto.json'), path.join(PAPELERA, 'mudanza-' + marca(), 'manifiesto.json'));
    if (fs.existsSync(FALLIDA)) mover(FALLIDA, path.join(PAPELERA, 'rust-fallido-' + marca(), PROGRAMA));
    log(`Mudanza a Rust: la versión ${st.migracion.version} no arrancó en esta PC; Pandora sigue con Electron y no lo vuelve a intentar con esa versión.`);
    return true;
  }

  return { revisar, alArrancar, vigilar, revertir, limpiarFallida, pendiente };
}

module.exports = { crear, versionWebView2 };
