// Эталон правок карты: applyEdits() из edits.js на кусках настоящей карты. node edits.mjs <ishodniki> <папка golden>
// «владелец»: часть его karta.json на карте без правок. «поверх»: новые правки на карте, где правки владельца уже есть, как в игре на Bevy.
import fs from 'node:fs';
import path from 'node:path';
import { load, world, fileOf, CORE } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), X = await load(src, CORE + " export { boundsOf, guess, classOf, scaleOf } from './edits.js';", path.join(out, '../.export')), K = globalThis.K;
const { M, L, E } = world(X, src), quiet = console.log; console.log = () => {};
const M0 = X.buildMap(), L0 = X.buildLayout(M0, () => {}, 1); console.log = quiet;
for (const h of L0.places) if (h.a) { const s = h.d < 0 ? 1 : -1; L0.lamps.push({ x: h.a.x - h.a.tz * 5.2 * s, y: h.y + 1.9, z: h.a.z + h.a.tx * 5.2 * s, k: 0.42 }); }

// Rust узнаёт свой круг дерева по месту: на обеих картах это должен быть тот же самый круг
for (const [name, l] of [['без правок', L0], ['с правками', L]]) { let bad = 0, n = 0; for (const t of l.types) for (const o of t.list) if (o.c) { n++; const q = l.circles.find((c) => Math.abs(c.x - o.x) < 2e-3 && Math.abs(c.z - o.z) < 2e-3); if (q !== o.c) { bad++; if (bad < 6) console.log(t.id, t.cls, o.x, o.z, 'свой', JSON.stringify({ ...o.c, own: undefined }), 'нашли', q && JSON.stringify({ ...q, own: undefined })); } } console.log(name, 'своих кругов', n, 'узнаны неверно', bad); }

const flat = { drive: (x, z, o) => M.drive(x, z, o), pads: [] };   // ровная земля в Bevy не перестраивается: площадки мимо карты
const r = (v) => (typeof v === 'number' ? Math.round(v * 1e6) / 1e6 : v), s3 = (s) => (Array.isArray(s) ? s : [s, s, s]);
/** Кусок карты вокруг точек */
function clip(l, pts, R = 34) {
  const near = (x, z, e = 0) => pts.some((p) => Math.abs(p[0] - x) < R + e && Math.abs(p[1] - z) < R + e), c = new Map(), own = (q) => { if (!c.has(q)) c.set(q, { ...q, own: undefined }); return c.get(q); }, xf = l.fauna.extra;
  const some = (a, f = (q) => near(q.x, q.z, 12)) => a.filter((q) => q && f(q)).map(own);
  const circles = some(l.circles), segs = l.segs.filter((q) => near(...q.a, 12) || near(...q.b, 12)).map((q) => ({ a: [...q.a], b: [...q.b], hard: q.hard, ...(q.rail ? { rail: 1 } : {}) }));
  const types = l.types.map((t) => ({ ...t, list: t.list.filter((o) => near(o.x, o.z)).map((o) => ({ ...o, live: undefined, rec: undefined, fix: undefined, c: o.c && c.get(o.c) })) })).filter((t) => t.list.length);
  return { types, circles, segs, lamps: some(l.lamps), smokes: some(l.smokes), poles: some(l.poles), places: l.places.filter((q) => near(q.a ? q.a.x : q.x, q.a ? q.a.z : q.z, 12)).map((q) => ({ ...JSON.parse(JSON.stringify({ ...q, rd: undefined, own: undefined, child: undefined, p: undefined })), ...(q.rd ? { rd: q.rd.id || q.rd } : {}) })), keep: l.keep.filter((q) => near(q.x, q.z)).map((q) => ({ ...q })), floors: l.floors.filter((q) => near(q[0], q[1])).map((q) => Array.from(q)), fauna: { herds: l.fauna.herds.map((h) => ({ ...h, p: undefined })), birds: [], extra: { ...xf, fires: some(xf.fires), cables: [], cascade: null } } };
}
const strip = (q) => { const o = {}; for (const k in q) if (!['own', 'child', 'p', 't0', 'i'].includes(k) && q[k] !== undefined) o[k] = q[k]; return o; };
const shot = (l) => JSON.parse(JSON.stringify({
  types: l.types.map((t) => ({ file: fileOf(t) + '.glb', id: t.id, seed: t.seed, over: t.over || {}, cls: t.cls, list: t.list.map((o) => [o.x, o.y, o.z, o.ry, ...s3(o.s), o.pitch || 0, o.tint ?? 1]) })), keep: l.keep.map((k) => [k.x, k.z, k.r]), floors: l.floors.map((f) => Array.from(f)),
  about: { circles: l.circles.map(strip), segs: l.segs.map(strip), lamps: l.lamps.map(strip), smokes: l.smokes.map(strip), places: l.places.map(strip), poles: l.poles.map((q) => q && strip(q)), fauna: { herds: l.fauna.herds.map(strip), birds: [], extra: { fires: l.fauna.extra.fires.map(strip) } } },
}, (k, v) => r(v)));
const cases = [], run = (name, l, edits) => { const before = shot(l), res = X.applyEdits({ ...flat, pads: [] }, l, JSON.parse(JSON.stringify(edits))); cases.push({ name, edits, before, after: shot(l), res }); console.log(name, 'правок', edits.items.length, JSON.stringify(res), 'предметов', before.types.reduce((a, t) => a + t.list.length, 0)); };

/* 1. правки владельца */
{
  // модели, которые владелец убрал совсем, не выгружены: Rust не знает их размеров, на готовой карте таких и нет
  const have = new Set(L.types.map((t) => t.key)), key0 = new Map(L0.types.flatMap((t) => t.list.map((o) => [`${t.id}|${o.x.toFixed(2)}|${o.z.toFixed(2)}`, t.key]))), known = (q) => !q.at || have.has(key0.get(`${q.id}|${q.at[0].toFixed(2)}|${q.at[1].toFixed(2)}`));
  const odd = (q) => q.as || q.pad || Array.isArray(q.to?.[4]) || q.over, items = E.items.filter((q, i) => known(q) && (i % 5 === 0 || (odd(q) && i % 2 === 0))), pts = items.flatMap((q) => [q.at, q.to].filter(Boolean));
  run('владелец', clip(L0, pts, 14), { v: 1, items: items.map(({ pad, ...q }) => q) });   // ровная земля отдельно, в pads.mjs
}
/* 2. новые правки поверх */
{
  const all = L.types.flatMap((t) => t.list.map((o) => ({ t, o }))), pick = (f, n = 1, skip = 0) => all.filter(f).slice(skip, skip + n), at = ({ t, o }) => ({ id: t.id, at: [+o.x.toFixed(2), +o.z.toFixed(2)] }), to = ({ o }, dx, dz, dy = 0, a = 0, k = 1, p = 0) => [r(o.x + dx), r(o.z + dz), dy, r(o.ry + a), Array.isArray(o.s) ? o.s.map((v) => r(v * k)) : r(o.s * k), r((o.pitch || 0) + p)];
  const id = (re) => (q) => re.test(q.t.id), items = [], move = (q, ...a) => items.push({ ...at(q), to: to(q, ...a) }), first = (f) => { const q = pick(f)[0]; if (!q) throw new Error('нет такого на карте'); return q; };
  for (const q of pick((q) => q.o.c && q.t.cls === 'tree', 3, 200)) move(q, 1.5, -2, 0, 0.4, 1.2);
  for (const q of pick(id(/^lamp$/), 2)) move(q, -1, 2, 0.1, 1, 1.5);
  for (const q of pick(id(/^house/), 2)) move(q, 3, 2, 0.2, 0.5, 0.9);
  for (const q of pick(id(/^picket$/), 3, 4)) move(q, 0.7, 0.4, 0, 0.2);
  for (const q of pick(id(/^guardrail$/), 2, 6)) move(q, 1, 1, 0, 0.3, 1, 0.05);
  for (const q of pick(id(/^(powerpole|pole_concrete)$/), 2, 3)) move(q, 2, 0, 0, 0.1);
  for (const q of pick((q) => q.t.cls === 'rock' && q.o.c, 2, 5)) move(q, 1, 0, -0.2, 2, 2);
  for (const q of [first(id(/^overlook$/)), first(id(/^ail$/)), first(id(/^banya$/)), ...pick(id(/^picket$/), 1, 20), ...pick((q) => q.o.c && q.t.cls === 'tree', 2, 900)]) items.push({ ...at(q), del: 1 });
  { const [a, b] = [pick(id(/^sign_curve$/))[0], L.types.filter((t) => t.id === 'sign_curve')[1]]; items.push({ ...at(a), to: to(a, 0.5, 0, 0, 0.1), as: { seed: b.seed, over: b.over } }); }
  const h = first(id(/^house/)); for (const [name, x, z] of [['bench', 20, 4], ['boulder', 24, 0], ['spruce', 28, 4], ['lamp', 20, 12], ['picket', 26, 10], ['woodpile', 22, 16], ['house_porch', 40, 20]]) { const t = L.types.find((q) => q.id === name); if (t) items.push({ id: name, add: 1, seed: t.seed, ...(Object.keys(t.over || {}).length ? { over: t.over } : {}), cls: t.cls, to: [r(h.o.x + x), r(h.o.z + z), 0.05, 0.7, 1.1, 0] }); }
  items.push({ id: 'lamp', add: 1, seed: L.types.find((t) => t.id === 'lamp' && !Object.keys(t.over || {}).length).seed, cls: 'prop', to: [r(h.o.x + 10), r(h.o.z + 18), 0, 0.5, 1, 0], col: [['c', 0, 0, 0.2, 1], ['l', 1.5, 5.95, 0, 1]] }, { id: 'bench', at: [1, 1], to: [2, 2, 0, 0, 1, 0] });
  const w = first((q) => q.t.cls === 'tree' && q.o.c && Math.hypot(q.o.x, q.o.z) > 700).o, b = first((q) => q.t.cls === 'rock' && Math.hypot(q.o.x, q.o.z) > 900).o, clear = [[r(w.x), r(w.z), 11.5, 0], [r(b.x), r(b.z), 9, 1]];
  run('поверх', clip(L, [...items.flatMap((q) => [q.at, q.to].filter(Boolean)), ...clear], 20), { v: 1, items, clear, herds: [{ id: 'goat', n: 2, x: 10, z: 20, r: 6 }] });
}
/* 3. коробки грубой ступени и форма для новой модели */
const shapes = L.types.map((t) => { const b = X.boundsOf(t.id, t.seed, t.over); return [fileOf(t) + '.glb', t.cls, b.lo.map(r), b.hi.map(r), X.guess(t.id, t.cls, b), X.classOf({ types: [] }, t.id, t.seed, t.over)]; });
const s = JSON.stringify({ cases, shapes }); fs.writeFileSync(path.join(out, 'edits.json'), s); console.log('edits.json', Math.round(s.length / 1000), 'КБ');
