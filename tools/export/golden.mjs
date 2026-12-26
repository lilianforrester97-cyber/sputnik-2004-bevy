// Эталон для сверки: числа, которые выдаёт нынешняя игра. Код на Rust обязан их повторить. node golden.mjs <ishodniki> <папка>
import fs from 'node:fs';
import path from 'node:path';
import { load, world, CORE } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)); fs.mkdirSync(out, { recursive: true });
const X = await load(src, CORE + " export { Car, Colliders } from './car.js'; export { passport } from './garage.js';", path.join(out, '../.export')), K = globalThis.K, put = (f, o) => { const s = JSON.stringify(o); fs.writeFileSync(path.join(out, f), s); console.log(f, Math.round(s.length / 1000), 'КБ'); };

/* 1. случайность и шум: на них стоит вся карта */
{
  const keys = ['', 'decals', 'Ель', 'house_porch:1', 'mesh/tone'], r = new K.Rand('golden'), pts = Array.from({ length: 400 }, () => [r.f(-300, 300), r.f(-40, 40), r.f(-300, 300), r.i(0, 99)]);
  put('math.json', { rand: keys.map((key) => { const q = new K.Rand(key), s = new K.Rand(key).sub('ветки'); return { key, seed: q.s, next: Array.from({ length: 16 }, () => q.next()), sub: Array.from({ length: 4 }, () => s.next()) }; }), noise: pts.map((p) => [...p, K.noise(...p)]), fbm: pts.slice(0, 120).map((p) => [...p, K.fbm(p[0] / 40, p[1] / 40, p[2] / 40, p[3], 4)]), smooth: [-1, 0, 0.2, 0.5, 0.9, 1, 3].map((x) => [x, K.smooth(0, 1, x), K.smooth(1, 0, x)]) });
}

/* 2. карта */
const { M, L } = world(X, src), r = new K.Rand('golden-map'), any = Array.from({ length: 700 }, () => [r.f(-2390, 2390), r.f(-1690, 1690)]), road = M.roads.flatMap((q) => Array.from({ length: 40 }, () => { const a = q.at(r.f(0, q.len), r.f(-9, 9)); return [a.x, a.z]; })), P = [...any, ...road], O = {};
put('map.json', {
  roads: M.roads.map((q) => ({ id: q.id, n: q.n, ds: q.ds, len: q.len, closed: q.closed, rank: q.rank, bridges: q.bridges, samples: Array.from({ length: Math.ceil(q.n / 25) }, (_, k) => { const i = k * 25; return [i, q.X[i], q.Y[i], q.Z[i], q.TX[i], q.TZ[i], q.KAP[i], q.BANK[i], q.BR[i]]; }) })),
  water: any.slice(0, 200).map(([x, z]) => [x, z, X.riverD(x, z), X.riverW(x), X.waterY(x), X.lakeD(x, z), X.shore(x, z)]),
  base: P.map(([x, z]) => [x, z, X.base(x, z), M.baseAt(x, z)]), ground: P.map(([x, z]) => [x, z, M.ground(x, z), M.mesh(x, z)]),
  drive: P.map(([x, z]) => { const o = M.drive(x, z, O); return [x, z, o.h, o.type, o.d, o.s, o.r ? o.r.id : null]; }),
});

/* 3. машины: одинаковый ввод, состояние каждые 0,25 с */
{
  const V = Object.fromEntries(JSON.parse(fs.readFileSync(path.join(src, 'cars3/out/models.json'), 'utf8')).map((D) => { const p = X.passport(D); return [p.id, p]; })), col = new X.Colliders(L), S = { wet: 0, snowCover: 0, rain: 0, fog: 0, night: 0, snow: 0, sunEl: 30 }, dt = 1 / 60;
  const input = (t) => ({ throttle: t < 9 ? 0.8 : t < 12 ? 0 : 0.5, brake: t >= 9 && t < 11 ? 0.9 : 0, steer: 0.35 * Math.sin(t * 0.9), hand: t > 15 && t < 15.6 });
  const drive = (id, on, seconds, env = S, tow = null) => {
    const flat = { drive: (x, z, o) => { o.h = 0; o.type = 'asphalt'; o.d = 0; o.s = 0; return o; }, at: () => ({ x: 0, y: 0, z: 0, tx: 1, tz: 0 }) }, none = { at: () => [] }, m = on === 'flat' ? flat : M, c = new X.Car(m, on === 'flat' ? none : col, V[id]), rows = [];
    if (on === 'flat') c.place(0, 0); else c.place(on, 1.78, 1); if (tow) { const t = new X.Car(m, on === 'flat' ? none : col, V[tow]); c.tow = t; t.car = c; c.pull(); }
    for (let i = 0; i < seconds * 60; i++) { if (i % 15 === 0) rows.push([i, ...c.p.toArray(), ...c.q.toArray(), ...c.v.toArray(), ...c.w.toArray(), c.rpm, c.gear, c.steer, c.slip, ...(c.tow ? c.tow.p.toArray() : [])]); c.update(dt, input(i * dt), env); }
    return { id, on, seconds, env: { wet: env.wet, snowCover: env.snowCover }, tow, rows };
  };
  const ids = Object.keys(V).filter((id) => !V[id].trailer), runs = [...ids.map((id) => drive(id, 'flat', 10)), drive('bmw-e34-touring', 40, 18), drive('bmw-e34-touring', 2300, 18, { ...S, wet: 1 }), drive('niva', 5200, 18, { ...S, snowCover: 1 }), drive('niva', 'flat', 14, S, 'mmz81021')];
  put('cars.json', { dt, input: 'throttle: t<9 0.8, t<12 0, иначе 0.5; brake: 9<=t<11 0.9; steer: 0.35*sin(0.9 t); hand: 15<t<15.6', fields: ['кадр', 'p3', 'q4 xyzw', 'v3', 'w3', 'rpm', 'gear', 'steer', 'slip', 'p3 прицепа'], runs });
}
