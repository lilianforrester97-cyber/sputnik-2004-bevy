// Номерные знаки машин: рисует тот же код, что в car.js, на canvas в браузере. node plates.mjs <ishodniki> <assets> [браузер]
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'textures/plates'), tmp = path.join(out, '../.export'); fs.mkdirSync(dir, { recursive: true }); fs.mkdirSync(tmp, { recursive: true });
const exe = [process.argv[4], process.env.CHROME, process.env.LEGION_BROWSER_EXECUTABLE, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/chromium'].filter(Boolean).find((p) => fs.existsSync(p));
const code = fs.readFileSync(path.join(src, 'game/src/car.js'), 'utf8'), a = code.indexOf("const c = document.createElement('canvas'), k = 2"), b = code.indexOf('const tx = new THREE.CanvasTexture(c)', a); if (a < 0 || b < 0) throw new Error('в car.js не найдено рисование номера');
const cars = JSON.parse(fs.readFileSync(path.join(out, 'vehicles/passports.json'), 'utf8')).vehicles, jobs = []; for (const [id, v] of Object.entries(cars)) for (const sq of new Set((v.model.plates || []).map((p) => (p[4] ? 1 : 0)))) jobs.push({ name: id + (sq ? '-sq' : ''), n: v.model.plate, sq });
// шрифт: узкий жирный, как в игре; берётся файл из assets/fonts, если он есть
const font = fs.existsSync(path.join(out, 'fonts')) ? fs.readdirSync(path.join(out, 'fonts')).find((f) => /condensed|narrow/i.test(f) && /\.(ttf|otf)$/i.test(f)) : null, face = font ? `@font-face{font-family:"Arial Narrow";font-weight:700;src:url(data:font/ttf;base64,${fs.readFileSync(path.join(out, 'fonts', font)).toString('base64')})}` : '';
const page = path.join(tmp, 'plates.html');
fs.writeFileSync(page, `<!doctype html><meta charset="utf-8"><style>${face}</style><pre id="out"></pre><script>const draw=(n,sq)=>{${code.slice(a, b)} return c.toDataURL('image/png');};document.fonts.load('700 80px "Arial Narrow"').then(()=>{document.getElementById('out').textContent=JSON.stringify(${JSON.stringify(jobs)}.map((j)=>[j.name,draw(j.n,j.sq)]));});</script>`);
const html = execFileSync(exe, ['--headless=new', '--no-sandbox', '--disable-gpu', '--disable-dev-shm-usage', '--user-data-dir=' + path.join(tmp, 'browser'), '--virtual-time-budget=5000', '--dump-dom', 'file://' + page], { maxBuffer: 1 << 28, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
const list = JSON.parse(html.match(/<pre id="out">([\s\S]*?)<\/pre>/)[1]); for (const [name, url] of list) fs.writeFileSync(path.join(dir, name + '.png'), Buffer.from(url.split(',')[1], 'base64'));
console.log('номеров', list.length, 'шрифт', font || 'системный');
