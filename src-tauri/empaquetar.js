// Arma el zip portátil de la versión en Rust. Uso, desde la raíz del repositorio (después de `cargo build --release`):
//   node src-tauri/empaquetar.js <carpeta de salida>
// Deja en la carpeta de salida:
//   PandorasBox-<versión>-rust-win-x64.zip   el zip para el release (carpeta «Pandora's Box» con Pandora.exe, public, docs…)
//   pandora.exe                              el mismo programa suelto: el actualizador lo baja del release v<versión>
// Los archivos de la pantalla salen tal como están en git (commit actual, saltos de línea LF), así que el actualizador los
// reconoce por su huella y no vuelve a bajarlos. Si hay cambios sin guardar en public/, se detiene.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const raiz = path.resolve(__dirname, '..');
const salida = path.resolve(process.argv[2] || path.join(raiz, 'src-tauri', 'target', 'zip'));
// El tar de Windows (bsdtar, sabe hacer zip); el de Git para Windows es GNU tar y no entiende «D:».
const TAR = [path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'tar.exe')].find(f => fs.existsSync(f)) || 'tar';
const git = (...a) => execFileSync('git', ['-c', 'core.autocrlf=false', ...a], { cwd: raiz, maxBuffer: 1 << 28 });
const version = /^\s*version\s*=\s*"([^"]+)"/m.exec(fs.readFileSync(path.join(__dirname, 'Cargo.toml'), 'utf8'))[1];
const exe = path.join(__dirname, 'target', 'release', 'pandora.exe');
if (!fs.existsSync(exe)) throw new Error('falta ' + exe + ' (cargo build --release)');
if (git('status', '--porcelain', '--', 'public', 'docs/GUIA.md').toString().trim()) throw new Error('public/ o docs/GUIA.md tienen cambios sin commit');

const nombre = `PandorasBox-${version}-rust-win-x64`;
const trabajo = path.join(salida, nombre);
const app = path.join(trabajo, "Pandora's Box");
fs.rmSync(trabajo, { recursive: true, force: true });
fs.mkdirSync(app, { recursive: true });

// 1. Pantalla, guía, licencias: tal como están en git.
const incluir = ['public', 'docs/GUIA.md', 'LICENSE', 'THIRD_PARTY.md'];
const tar = path.join(trabajo, 'git.tar');
fs.writeFileSync(tar, git('archive', '--format=tar', 'HEAD', ...incluir));
execFileSync(TAR, ['-xf', tar, '-C', app]);
fs.rmSync(tar);
// 2. El programa.
fs.copyFileSync(exe, path.join(app, 'Pandora.exe'));
// 3. LEEME con la versión.
fs.writeFileSync(path.join(app, 'LEEME.txt'), fs.readFileSync(path.join(__dirname, 'LEEME.txt'), 'utf8').replace('{VERSION}', version).replace(/\r?\n/g, '\r\n'));
// 4. Licencias de las librerías de Rust que van dentro del programa (solo las que se compilan para Windows).
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc'], { cwd: __dirname, maxBuffer: 1 << 28 }));
const usados = new Set(meta.resolve.nodes.map(n => n.id));
const paquetes = meta.packages.filter(p => usados.has(p.id) && p.name !== 'pandora').sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
fs.writeFileSync(path.join(app, 'THIRD_PARTY-rust.md'), [
  '# Librerías de Rust dentro de Pandora.exe', '',
  `Generado con \`cargo metadata\` para la versión ${version}. Cada una conserva su licencia; el texto completo está en su repositorio.`, '',
  '| Librería | Versión | Licencia | Repositorio |', '|---|---|---|---|',
  ...paquetes.map(p => `| ${p.name} | ${p.version} | ${p.license || '(ver repositorio)'} | ${p.repository || ''} |`), '',
].join('\n'));
// 5. Estado del actualizador: qué commit y qué archivos trae (para quitar después los que GitHub ya no tenga).
const sha = git('rev-parse', 'HEAD').toString().trim();
const archivos = git('ls-files', '--', 'public', 'docs/GUIA.md').toString().trim().split('\n');
fs.mkdirSync(path.join(app, 'datos', 'actualizacion'), { recursive: true });
fs.writeFileSync(path.join(app, 'datos', 'actualizacion', 'estado.json'), JSON.stringify({ sha, archivos, instalada: new Date().toISOString() }, null, 2));
// 6. Zip y programa suelto.
const zip = path.join(salida, nombre + '.zip');
fs.rmSync(zip, { force: true });
execFileSync(TAR, ['-a', '-c', '-f', zip, "Pandora's Box"], { cwd: trabajo });
fs.copyFileSync(exe, path.join(salida, 'pandora.exe'));
const suma = f => crypto.createHash('sha256').update(fs.readFileSync(f)).digest('hex');
console.log(`Versión ${version} (commit ${sha.slice(0, 7)})`);
console.log(`${zip}  ${(fs.statSync(zip).size / 1e6).toFixed(1)} MB  sha256 ${suma(zip)}`);
console.log(`${path.join(salida, 'pandora.exe')}  ${(fs.statSync(exe).size / 1e6).toFixed(1)} MB  sha256 ${suma(exe)}`);
console.log(`Carpeta para probar: ${app}`);
