// Всё сразу: node tools/export/export.mjs <папка ishodniki> [папка assets] [браузер]
// Нужен Node 22 и один раз `npm ci` в ishodniki/web. Порядок важен только для вывесок: они рисуются до моделей.
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url)), src = path.resolve(process.argv[2] || ''), out = path.resolve(process.argv[3] || path.join(here, '../../assets')), T0 = Date.now();
if (!process.argv[2] || !fs.existsSync(path.join(src, 'game/src/main.js'))) { console.log('Укажите папку ishodniki из архива игры'); process.exit(1); }
if (!fs.existsSync(path.join(src, 'web/node_modules/esbuild'))) { console.log('Сначала выполните npm ci в папке', path.join(src, 'web')); process.exit(1); }
const run = (file, ...args) => new Promise((ok, no) => { const p = spawn(process.execPath, [path.join(here, file), ...args.map(String)], { stdio: 'inherit' }); p.on('exit', (c) => (c ? no(new Error(file + ': код ' + c)) : ok())); });
const parts = Math.max(1, Math.min(4, os.cpus().length - 1)), golden = path.join(here, '../../crates/core/tests/golden');
await run('signs.mjs', src, out, ...(process.argv[4] ? [process.argv[4]] : [])).catch((e) => console.log('Вывески останутся белыми:', e.message));
await Promise.all([run('sound.mjs', src, out), run('textures.mjs', src, out), run('vehicles.mjs', src, out)]);
await Promise.all([run('world.mjs', src, out), run('golden.mjs', src, golden), run('fleet.mjs', src, golden), run('edits.mjs', src, golden), run('pads.mjs', src, golden), run('animals.mjs', src, out)]);
await run('blades.mjs', src, out);
await Promise.all(Array.from({ length: parts }, (_, i) => run('models.mjs', src, out, i, parts)));
const list = Array.from({ length: parts }, (_, i) => JSON.parse(fs.readFileSync(path.join(out, '../.export', `models-${i}.json`), 'utf8'))).flat().sort((a, b) => a.file.localeCompare(b.file, 'en'));
fs.writeFileSync(path.join(out, 'models/index.json'), JSON.stringify(list, null, 1)); console.log(`Готово за ${Math.round((Date.now() - T0) / 1000)} с: моделей ${list.length}, папка ${out}`);
