// Эталон звука: что считает и чем управляет audio.js. node audio.mjs <ishodniki> <папка crates/mixer/tests/golden>
// Web Audio в node нет, поэтому узлы ненастоящие: запоминают цели параметров, разовые звуки и ноты. Сами отсчёты снимает audio-render.mjs.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), FS = 48000, BLOCK = 128;
fs.mkdirSync(out, { recursive: true });
class P { constructor() { this.value = 0; this.goal = 0; } setTargetAtTime(v) { this.goal = v; } setValueAtTime(v) { this.goal = v; } linearRampToValueAtTime(v) { this.goal = v; } }
globalThis.AudioBuffer = class { constructor(o) { this.o = o; this.ch = []; } get duration() { return this.o.length / this.o.sampleRate; } copyToChannel(x, i) { this.ch[i] = x; } };
const node = () => { const n = { connect() {}, disconnect() {}, start() {}, stop() {} }; for (const k of ['gain', 'frequency', 'Q', 'pan', 'delayTime', 'playbackRate', 'threshold', 'knee', 'ratio', 'attack', 'release']) n[k] = new P(); return n; };
class Ctx { constructor() { this.currentTime = 0; this.sampleRate = FS; this.destination = node(); } }
for (const k of ['Gain', 'BiquadFilter', 'WaveShaper', 'DynamicsCompressor', 'Delay', 'StereoPanner', 'BufferSource', 'Convolver']) Ctx.prototype['create' + k] = node;
const { GameAudio } = await import(pathToFileURL(path.join(src, 'game/mods/audio.js')));
const pack = JSON.parse(fs.readFileSync(path.join(src, 'snd/pack.json'))), rng = (s) => () => { s = (s + 0x6D2B79F5) | 0; let t = Math.imul(s ^ (s >>> 15), 1 | s); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const make = () => { const g = new GameAudio(), c = new Ctx(); g.pack = pack; g.start(c); return [g, c]; };
const [g, c] = make(), short = (x) => (Number.isInteger(x) ? x : +x.toPrecision(10));

/* 1. буферы: порядок как в Snd из bank.rs */
const b = g.b, I = g.I, all = {
  start: b.start, dstart: b.dstart, kick: b.kick, horn: g.rings.horn, vhorn: g.rings.vhorn, bhorn: g.rings.bhorn, gravel: g.rings.gravel,
  white: b.white, pink: b.pink, low: b.low, stones: b.gravel, squeal: b.squeal, rain: b.rain, roof: b.roof, river: b.river, cricket: b.cricket,
  bird0: b.birds[0], bird1: b.birds[1], bird2: b.birds[2], bird3: b.birds[3], raven: b.raven, dog: b.dog, thunder0: b.thunder[0], thunder1: b.thunder[1],
  tick: b.tick, tock: b.tock, thump: b.thump, knock: b.knock, clunk: b.clunk, crash: b.crash, wiper: b.wiper, click: b.click, hover: b.hover, open: b.open, shutter: b.shutter, tune: b.tune,
  keys: I.keys.b, bass: I.bass.b, bell: I.bell.b, flute: I.flute.b, gtr: I.gtr.b, pad: I.pad.b, drum: I.kick.b, rim: I.rim.b, hat: I.hat.b, brush: I.brush.b,
}, names = Object.keys(all);
const look = (o) => ({ rate: o.o.sampleRate, ch: o.ch.map((x) => ({ n: x.length, rms: Math.sqrt(x.reduce((s, v) => s + v * v, 0) / x.length), peak: x.reduce((m, v) => Math.max(m, Math.abs(v)), 0), some: Array.from({ length: 16 }, (_, k) => { const i = Math.floor((k + 0.5) / 16 * x.length); return [i, x[i]]; }) })) });
const sounds = names.map((k) => ({ name: k, ...look(all[k]) }));
const engines = Object.fromEntries(Object.entries(g.bank).map(([k, L]) => [k, L.map((q) => ({ ref: q.ref, ...look(q.buf) }))]));

/* 2. формулы кадра: между ключами вход меняется линейно, выход записан раз в 5 кадров */
const r = rng(77), IDS = ['bmw-e34-touring', 'mark2', 'vaz-2107', 'niva', 'vaz2109', 'mosk2141', 'oka', 'uaz469', 'buhanka', 'volga', 'gazelle', 'zil130', 'paz3205', 'ural4320', 'kamaz5410', 'mtz82', 'uralmoto', 'izh'], SURF = ['asphalt', 'gravel', 'dirt', 'grass', 'water'];
const f = (a, z) => +(a + (z - a) * r()).toFixed(3), i = (n) => Math.floor(r() * n), yes = (p) => (r() < p ? 1 : 0), FRAMES = 25;
const keys = Array.from({ length: 144 }, (_, k) => {
  const kmh = yes(0.15) ? 0 : f(0, 160), one = SURF[i(5)], mix = yes(0.4), rain = yes(0.4) ? f(0, 1) : 0, snow = yes(0.3) ? f(0, 1) : 0;
  return {
    dt: [1 / 60, 1 / 144, 1 / 30][k % 3], mode: ['drive', 'drive', 'drive', 'drive', 'menu', 'pause', 'photo', 'drive'][k % 8], voice: Math.floor(k / 8), hood: yes(0.2), engine: k === 77 ? 0 : 1, horn: yes(0.2), blink: yes(0.4), wipers: i(3), gear: ['N', 'R', '1', '2', '3', '4'][i(6)],
    ground: [1, 1, 1, 1].map(() => yes(0.9)), surface: [0, 1, 2, 3].map(() => (mix ? SURF[i(5)] : one)), okey: Math.floor(k / 6), ovoice: (k * 5) % 18, ohorn: yes(0.3), hit: yes(0.2) ? f(0, 1) : 0, thunder: yes(0.3) ? f(0.6, 4.6) : 0,
    x: { ear: [f(-9, 9), f(1, 5), f(-9, 9)], dir: [f(-1, 1), f(-0.3, 0.3), f(-1, 1)], pos: [f(-3, 3), 0, f(-3, 3)], vel: [f(-30, 30), f(-2, 2), f(-30, 30)], opos: [f(-160, 160), f(-5, 5), f(-160, 160)], ovel: [f(-30, 30), 0, f(-30, 30)],
      num: [kmh, f(600, 6900), f(4000, 7000), f(-0.1, 1.1), f(0, 1.2), f(0, 110), f(300, 6000), f(0, 24), yes(0.5) ? f(0, 1) : 0, rain, snow, f(0, 1), yes(0.3) ? f(0, 1) : 0, f(0, 1), f(0, 1), f(0, 1), f(0, 1)], slip: [f(0, 1), f(0, 1), f(0, 1), f(0, 1)] },
  };
});
const lerp = (p, q, t) => p.map((v, k) => v + (q[k] - v) * t), rows = [], shots = [], name = (buf) => names.findIndex((k) => all[k] === buf);
g.setVolume({ master: 0.8, engine: 0.8, nature: 0.8, radio: 0.35 }); g.r = rng(4242); g._note = () => {}; let frame = 0, T = 0;
g._shot = (buf, dest, gain, rate = 1, pan = 0, when = 0, lp = 0, echo = 0) => { shots.push([frame, name(buf), gain, rate, pan, when ? when - c.currentTime : 0, lp, echo].map(short)); };
const S = { car: { wheels: [{}, {}, {}, {}] }, other: {}, cam: {}, near: {} };
for (let k = 0; k + 1 < keys.length; k++) for (let j = 0; j < FRAMES; j++, frame++) {
  const A = keys[k], t = j / FRAMES, v = Object.fromEntries(Object.keys(A.x).map((n) => [n, lerp(A.x[n], keys[k + 1].x[n], t)])), n = v.num, w = S.car, o = S.other;
  T += A.dt; c.currentTime = Math.floor(T * FS / BLOCK) * BLOCK / FS;
  S.mode = A.mode; S.cam.pos = v.ear; S.cam.dir = v.dir; S.cam.name = A.hood ? 'hood' : 'chase';
  Object.assign(w, { id: IDS[A.voice % 18], pos: v.pos, vel: v.vel, kmh: n[0], rpm: n[1], red: n[2], throttle: n[3], slip: n[4], gear: A.gear, engine: !!A.engine, horn: !!A.horn, blink: !!A.blink, wipers: A.wipers, hit: j === 3 ? A.hit : 0 });
  w.wheels.forEach((q, m) => { q.ground = !!A.ground[m]; q.slip = v.slip[m]; q.surface = A.surface[m]; });
  Object.assign(o, { id: IDS[A.ovoice], key: A.okey, pos: v.opos, vel: v.ovel, kmh: n[5], rpm: n[6], horn: !!A.ohorn });
  Object.assign(S, { time: n[7], night: n[8], rain: n[9], snow: n[10], wet: n[11], snowCover: n[12], wind: n[13], thunderIn: j === 7 ? A.thunder : 0 }); Object.assign(S.near, { river: n[14], village: n[15], forest: n[16] });
  g.update(S, A.dt);
  if (frame % 5 === 4) {
    const E = g.E, O = g.O, l = g.l, V = (q) => [q.o.v, ...q.L.flatMap((e) => [e.g.v, e.s.playbackRate.goal])], H = (h) => ['horn', 'vhorn', 'bhorn'].flatMap((e) => [h[e].g.v, h[e].r.v]);
    rows.push({
      bus: [g.engineD.v, g.natureD.v, g.radioD.v], mind: [g.load, g.gust, ...SURF.map((e) => g.sf[e])], own: [E.f1.v, E.f2.v, E.outP.v, E.panP.v, ...H(g.horn), ...V(E.v)], other: [O.gP.v, O.lpP.v, O.panP.v, ...H(g.ohorn), ...V(O.v)],
      beds: ['asphalt', 'hum', 'hiss', 'gravel', 'dirt', 'grass', 'snow', 'splash', 'aero', 'scrape', 'squeal', 'otire', 'rain', 'roof', 'river', 'wind', 'leaves', 'howl', 'howl2', 'cricket', 'rhiss'].map((e) => { const q = l[e]; return [q.g.v, q.r.v, q.f.v, ...(['asphalt', 'hum', 'hiss', 'snow', 'aero', 'otire', 'howl', 'howl2'].includes(e) ? [q.f0.v] : [])]; }).flat(),
    });
    for (const q of Object.values(rows.at(-1))) q.forEach((x, m) => (q[m] = short(x)));
  }
}

/* 3. ноты трёх станций */
const [h] = make(), notes = [0, 1, 2].map((k) => {
  const L = []; h._note = (inst, midi, t, vel, pan, bus, dur = 0, atk = 0) => { L.push([names.findIndex((e) => all[e] === g.I[Object.keys(h.I).find((q) => h.I[q] === inst)].b), midi, t, vel, pan, dur, atk].map(short)); };
  for (let now = 0; now < 90; now += 0.1) h._seq(h.sts[k], k, now); return L;
});

const text = JSON.stringify({ sounds, engines, frames: FRAMES, keys, rows, shots, notes });
fs.writeFileSync(path.join(out, 'audio.json'), text);
console.log('audio.json', Math.round(text.length / 1000), 'КБ: буферов', sounds.length, 'строк', rows.length, 'разовых звуков', shots.length, 'нот', notes.map((L) => L.length).join(' '));
