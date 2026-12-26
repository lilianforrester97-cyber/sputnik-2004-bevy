// Эталон самого звука: audio.js играет в настоящем браузере, в OfflineAudioContext, 48 кГц. Громкость кусками по 0,25 с и короткие отрывки отсчётов.
// node audio-render.mjs <ishodniki> <папка crates/mixer/tests/golden> [путь к браузеру] [папка для целых записей .f32]
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), full = process.argv[5], tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sputnik-audio-'));
const guess = [process.argv[4], process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean), exe = guess.find((p) => fs.existsSync(p));
if (!exe) { console.log('Браузер не найден, укажите путь третьим параметром'); process.exit(1); }

// сцены: секунд, радио (null выключено) и что меняется в состоянии; t время, k номер шага. Те же сцены в tests/render.rs
const page = `<!doctype html><meta charset="utf-8"><script type="module">
import { GameAudio } from '/audio.js'; const pack = await (await fetch('/pack.json')).json(), STEP = 1024, FS = 48000;
const base = () => ({ dt: STEP / FS, mode: 'drive', time: 13, night: 0, rain: 0, snow: 0, wind: 0, wet: 0, snowCover: 0, thunderIn: 0, cam: { name: 'chase', pos: [-6, 1.9, 0], dir: [1, 0, 0] },
  car: { id: 'bmw-e34-touring', red: 6650, pos: [0, 0, 0], vel: [0, 0, 0], kmh: 0, rpm: 760, gear: 'N', throttle: 0, slip: 0, ground: 4, surface: 'asphalt', blink: false, horn: false, wipers: 0, engine: true, hit: 0, wheels: [0, 1, 2, 3].map(() => ({ ground: true, slip: 0, surface: 'asphalt' })) }, other: null, near: { river: 0, village: 0, forest: 0 } });
const soil = (S, s) => S.car.wheels.forEach((w) => (w.surface = s)), go = (S, rpm, gas, kmh, gear) => Object.assign(S.car, { rpm, throttle: gas, kmh, gear });
const SC = {
  idle: [8, null, () => {}],
  full3000: [8, null, (S) => go(S, 3000, 1, 60, '2')],
  coast3000: [8, null, (S) => go(S, 3000, 0, 60, '2')],
  full6000: [8, null, (S) => go(S, 6000, 1, 100, '3')],
  sweep: [8, null, (S, t) => go(S, 900 + 700 * t, 0.8, 10 + 12 * t, '2')],
  jumps: [6, null, (S, t) => { S.car.id = 'vaz2109'; S.time = 0; t < 1.5 ? go(S, 4600, 1, 0, 'N') : t < 3 ? go(S, 2300, 0, 0, 'N') : t < 4.5 ? go(S, 900, 0, 0, 'N') : go(S, 5200, 1, 0, 'N'); }],
  gravel: [8, null, (S) => { go(S, 2000, 0.5, 50, '2'); soil(S, 'gravel'); }],
  horn: [6, null, (S, t) => { S.car.horn = t > 2 && t < 3; }],
  slide: [6, null, (S) => { go(S, 4000, 0.7, 70, '2'); S.car.slip = 0.7; }],
  storm: [10, null, (S, t, k) => { S.mode = 'menu'; S.rain = 0.9; S.wind = 0.8; S.wet = 1; S.near.forest = 0.5; S.thunderIn = k === 60 ? 1 : 0; }],
  blizzard: [8, null, (S) => { S.mode = 'menu'; S.snow = 1; S.wind = 0.9; S.snowCover = 1; }],
  dawn: [14, null, (S) => { S.mode = 'menu'; S.time = 7; S.near.forest = 1; S.near.river = 0.4; S.near.village = 1; }],
  meet: [8, null, (S, t) => { go(S, 2600, 0.3, 60, '3'); S.car.vel = [16, 0, 0]; S.other = { id: 'zil130', key: 1, pos: [120 - 40 * t, 0, -3], vel: [-24, 0, 0], kmh: 86, rpm: 2300, horn: t > 2 && t < 2.6 }; }],
  swap: [6, null, (S, t) => { if (t > 2.5) S.car.id = 'uralmoto'; go(S, 1800, 0.4, 0, 'N'); }],
  chuya: [14, 0, (S) => { S.mode = 'menu'; }], volna: [14, 1, (S) => { S.mode = 'menu'; }], night: [14, 2, (S) => { S.mode = 'menu'; }],
};
for (const [name, [sec, radio, set]] of Object.entries(SC)) {
  const n = Math.round(sec * FS / STEP) * STEP, c = new OfflineAudioContext(2, n, FS), g = new GameAudio(); g.pack = pack; g.vol = { master: 0.8, engine: 0.8, nature: 0.8, radio: 0.35 }; g.start(c);
  if (radio === null) g.radio('off'); else if (radio) { g.st = radio - 1; g.radio('next'); }
  for (let k = 0; k * STEP < n; k++) c.suspend(k * STEP / FS).then(() => { const S = base(); set(S, k * STEP / FS, k); g.update(S, STEP / FS); c.resume(); });
  const b = await c.startRendering(), x = new Float32Array(n * 2), L = b.getChannelData(0), R = b.getChannelData(1); for (let i = 0; i < n; i++) { x[i * 2] = L[i]; x[i * 2 + 1] = R[i]; }
  await fetch('/scene/' + name, { method: 'POST', body: x });
}
// отклик фильтров и компрессор отдельно
const c = new OfflineAudioContext(1, 128, FS), F = new Float32Array([40, 200, 1000, 3000, 9000]), filters = [['lowpass', 900, 0.55, 0], ['lowpass', 5200, 0.6, 0], ['highpass', 130, 0.7, 0], ['bandpass', 520, 7, 0], ['bandpass', 900, 0.4, 0], ['peaking', 92, 0.9, 3.5], ['peaking', 118, 1.6, 7]].map(([type, f, q, db]) => { const b = c.createBiquadFilter(), m = new Float32Array(5), p = new Float32Array(5); b.type = type; b.frequency.value = f; b.Q.value = q; b.gain.value = db; b.getFrequencyResponse(F, m, p); return { type, f, q, db, m: [...m] }; });
await fetch('/filters', { method: 'POST', body: JSON.stringify({ at: [...F], filters }) }); await fetch('/done', { method: 'POST', body: '' });
</script>`;

const FS = 48000, scenes = {}; let extra = {}, child;
const pick = (x) => { const n = x.length / 2, W = FS / 4, rms = []; for (let a = 0; a + W <= n; a += W) rms.push([0, 1].map((c) => { let s = 0; for (let i = a; i < a + W; i++) s += x[i * 2 + c] ** 2; return +Math.sqrt(s / W).toPrecision(5); })); return { frames: n, rms, parts: [0.31, 0.62, 0.93].map((k) => { const a = Math.floor(n * k); return [a, Array.from(x.subarray(a * 2, a * 2 + 400), (v) => +v.toPrecision(5))]; }) }; };
const server = http.createServer((q, r) => {
  const parts = []; q.on('data', (d) => parts.push(d)); q.on('end', () => {
    const body = Buffer.concat(parts), send = (type, data) => { r.setHeader('content-type', type); r.end(data); };
    if (q.url === '/') return send('text/html', page); if (q.url === '/audio.js') return send('text/javascript', fs.readFileSync(path.join(src, 'game/mods/audio.js'))); if (q.url === '/pack.json') return send('application/json', fs.readFileSync(path.join(src, 'snd/pack.json')));
    if (q.url.startsWith('/scene/')) { const name = path.basename(q.url); scenes[name] = pick(new Float32Array(new Uint8Array(body).buffer)); if (full) fs.writeFileSync(path.join(full, name + '.f32'), body); console.log(name, scenes[name].frames / FS, 'с'); }
    if (q.url === '/filters') extra = JSON.parse(body); r.end();
    if (q.url === '/done') { const text = JSON.stringify({ scenes, ...extra }); fs.mkdirSync(out, { recursive: true }); fs.writeFileSync(path.join(out, 'render.json'), text); console.log('render.json', Math.round(text.length / 1000), 'КБ'); child.kill(); server.close(); }
  });
}).listen(0, '127.0.0.1', () => { child = spawn(exe, ['--headless=new', '--no-sandbox', '--disable-gpu', '--disable-dev-shm-usage', '--remote-debugging-port=0', '--user-data-dir=' + tmp, `http://127.0.0.1:${server.address().port}/`], { stdio: 'ignore' }); });
setTimeout(() => { console.log('браузер не успел'); child?.kill(); process.exit(1); }, 170000).unref();
