// Знаки, вывески и плакаты рисуются на canvas, поэтому им нужен браузер. Любой Chrome или Edge, без установки чего-либо.
// node signs.mjs <ishodniki> <assets> [путь к браузеру]   затем ещё раз models.mjs: картинки попадут внутрь GLB
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { load, world, scripts, fileOf, CORE } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'textures/signs'), tmp = path.join(out, '../.export'); fs.mkdirSync(dir, { recursive: true });
const guess = [process.argv[4], process.env.CHROME, process.env.LEGION_BROWSER_EXECUTABLE, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean), exe = guess.find((p) => fs.existsSync(p));
if (!exe) { console.log('Браузер не найден, укажите путь третьим параметром'); process.exit(1); }
const X = await load(src, CORE, tmp), { L } = world(X, src, { mesh: false }), items = new Map(globalThis.K.items.map((d) => [d.id, d])), jobs = L.types.filter((t) => items.get(t.id).textures).map((t) => ({ name: fileOf(t), id: t.id, seed: t.seed, over: t.over }));
const esc = (s) => s.replace(/<\/script/gi, '<\\/script'), page = path.join(tmp, 'signs.html');
fs.writeFileSync(page, `<!doctype html><meta charset="utf-8"><pre id="out"></pre>${(await scripts(src)).map((s) => `<script>${esc(s)}</script>`).join('\n')}<script>const J=${JSON.stringify(jobs)},R=[];for(const j of J){const d=K.items.find((q)=>q.id===j.id);try{const r=K.run(d,j.seed,0,j.over);for(const f in d.textures){const T=d.textures[f],c=document.createElement('canvas');c.width=T.w;c.height=T.h;T.draw(c.getContext('2d'),T.w,T.h,r.k,r.p);R.push([j.name+'-'+f,c.toDataURL('image/png')]);}}catch(e){R.push([j.name,'ERR '+e.message]);}}document.getElementById('out').textContent=JSON.stringify(R);</script>`);
const prof = path.join(tmp, 'browser'), html = execFileSync(exe, ['--headless=new', '--no-sandbox', '--disable-gpu', '--disable-dev-shm-usage', '--user-data-dir=' + prof, '--virtual-time-budget=20000', '--dump-dom', 'file://' + page], { maxBuffer: 1 << 29, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
const list = JSON.parse(html.match(/<pre id="out">([\s\S]*?)<\/pre>/)[1].replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&')); let n = 0;
for (const [name, url] of list) if (url.startsWith('ERR')) console.log(name, url); else { fs.writeFileSync(path.join(dir, name + '.png'), Buffer.from(url.split(',')[1], 'base64')); n++; }
console.log('картинок', n, 'из предметов', jobs.length, os.platform());
