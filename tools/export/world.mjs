// Запекает карту: рельеф, дороги, воду, мосты, дальние горы, трещины на асфальте и расстановку предметов.
// node world.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load, world, fileOf, CORE } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'world'); fs.mkdirSync(dir, { recursive: true });
const X = await load(src, CORE + " export * as THREE from 'three'; export { buildRiver, buildLake, buildBridges, buildRoad, buildDecals } from './terrain.js'; export { buildFar } from './far.js'; export { buildFalls } from './falls.js'; export { raw } from './raw.js';", path.join(out, '../.export'));
const { M, L, E, edits, leaves } = world(X, src), K = globalThis.K, T = X.THREE, put = (f, b) => { fs.writeFileSync(path.join(dir, f), b); console.log(f, Math.round(b.length / 1000), 'КБ'); };

/* ---------- рельеф ---------- */
{
  const tiles = X.tilesOf(M, leaves); let tris = 0;
  put('terrain.glb', glb(tiles.map((t, i) => {
    tris += t.p.length / 9; const n = t.n.length / 4, nor = new Float32Array(n * 3);
    for (let k = 0; k < n; k++) { const a = t.n[k * 4], b = t.n[k * 4 + 1], c = t.n[k * 4 + 2], l = Math.hypot(a, b, c) || 1; nor.set([a / l, b / l, c / l], k * 3); }
    // _AX: [вид поверхности, грунт, затенение, натоптанность], _AN.w: сколько сглаживать свет, см. relief.js tilesOf()
    return { name: 'tile' + i, prims: [weld({ POSITION: { data: t.p, size: 3 }, NORMAL: { data: nor, size: 3 }, COLOR_0: { data: t.c, size: 4, norm: true }, _AX: { data: t.x, size: 4, norm: true }, _AN: { data: t.n, size: 4, norm: true } })], node: { extras: { lo: t.lo, hi: t.hi } } };
  })));
  console.log('рельеф: плиток', tiles.length, 'треугольников', tris); const a = X.packLeaves(leaves); put('leaves.bin', Buffer.from(a.buffer, a.byteOffset, a.byteLength));   // i32 x4: уровень, i, j, какие стороны разбиты
}

/* ---------- всё, что игра строит как готовую геометрию three.js ---------- */
const RENAME = { position: 'POSITION', normal: 'NORMAL', uv: 'TEXCOORD_0' };
const attr = (a) => ({ data: a.array, size: a.itemSize, norm: a.normalized });
function geom(g) {
  const A = {}; for (const [k, a] of Object.entries(g.attributes)) { if (a.isInstancedBufferAttribute) continue; const n = RENAME[k] || (k === 'color' ? 'COLOR_0' : '_' + k.toUpperCase()); if ((a.itemSize * a.array.BYTES_PER_ELEMENT) % 4 === 0) A[n] = attr(a); }
  return { attrs: A, index: g.index ? Uint32Array.from(g.index.array) : undefined };
}
function group(o, names = () => null) {
  const meshes = []; let i = 0; o.updateMatrixWorld(true);
  o.traverse((q) => { if (!q.geometry?.attributes.position) return; const extras = { type: q.type, ...(q.count === undefined ? {} : { count: q.count }), ...(names(q, i) || {}) }, id = q.matrixWorld.equals(new T.Matrix4()) ? {} : { matrix: q.matrixWorld.toArray() }; meshes.push({ name: extras.name || (o.name || 'mesh') + i, prims: [{ ...geom(q.geometry), mode: q.isLineSegments ? 1 : q.isPoints ? 0 : 4 }], node: { ...id, extras } }); i++; }); return meshes;
}
const px = { col: new Uint8Array(4), nor: new Uint8Array(4), w: 1, h: 1 };
// asphalt: _AR = [поперёк, вдоль, износ, сплошная], _AS = [край асфальта, краска, устье слева, устье справа]; side: _AR = [поперёк, вдоль, край, 0 гравий 1 грунт 2 колея]
put('roads.glb', glb(group(X.buildRoad(M, { asphalt: px, old: px, gravel: px, dirt: px }), (q, i) => ({ name: (q.geometry.attributes.aS ? 'asphalt' : 'side') + i }))));
put('water.glb', glb([...group(X.buildRiver(), () => ({ name: 'river' })), ...group(X.buildLake(), () => ({ name: 'lake' })), ...group(X.buildFalls(M), () => ({ name: 'falls' }))]));
{ const s = new T.Scene(), far = X.buildFar(s, M); far.group.name = 'far'; put('far.glb', glb(group(far.group))); L.smokes.push(...far.smokes.map(([x, y, z]) => ({ x, y, z, on: true, far: true }))); }
{ const r = X.raw(X.buildBridges(M), null); put('bridges.glb', glb([{ name: 'bridges', prims: [weld({ POSITION: { data: r.pos, size: 3 }, COLOR_0: { data: r.col, size: 4, norm: true }, _AX: { data: r.ax, size: 4, norm: true } })] }])); }

/* ---------- трещины, ямы, заплатки: decalList() из main.js, она там не экспортируется ---------- */
{
  const tex = (n, mw, mh, depth) => ({ ...px, col: new Uint8Array(4), nor: new Uint8Array(4), n, mw, mh, depth }), marks = X.work('marks'), as = (l, n) => l.map((t, i) => tex(n + i, t.mw, t.mh, t.depth));
  const cr = as(marks.cr, 'crack'), ph = as(marks.ph, 'pothole'), pt = as(marks.pt, 'patch'), list = [], r = new K.Rand('decals');
  for (const rd of M.roads) if (rd.rank < 2) for (let s = 30; s < rd.len - 30; s += rd.rank ? r.f(9, 24) : r.f(20, 54)) { const br = rd.at(s).br, o = rd.rank || K.noise(s / 170, 1, 2, 71) > 0.1, t = r.f(), n0 = list.length; if (br) continue; if (t < 0.55) list.push({ tex: cr[r.i(0, 2)], x: r.f(-1.9, 1.9), w: 3.4, l: 3.4, s }); else if (t < 0.85 || !o) { const i = r.i(0, 2), w = pt[i].mw; list.push({ tex: pt[i], x: r.f(0.4 - rd.half + w / 2, rd.half - 0.4 - w / 2), w, l: pt[i].mh, s }); } else { const w = ph[0].mw; list.push({ tex: ph[0], x: r.pick([-2.6, -0.95, 0.95, 2.6]) * rd.half / 3.8, w, l: w, s, par: true }); } for (let i = n0; i < list.length; i++) list[i].rd = rd; }
  put('decals.glb', glb(group(X.buildDecals(M, list), (q, i) => ({ name: 'decal' + i, texture: list[i].tex.n, parallax: list[i].par ? list[i].tex.depth / list[i].tex.mw : 0 }))));
}

/* ---------- дороги числами: пока buildMap() не перенесён, Rust берёт их отсюда ---------- */
{
  const k = (A, n) => Array.from(A, (v) => +v.toFixed(n)), J = (q) => q.joins.map((j) => ({ road: j.p.id, sample: j.i, end: j.end, side: j.side ?? 0, through: !!j.through }));
  put('roads.json', Buffer.from(JSON.stringify(M.roads.map((q) => ({ id: q.id, name: q.name, type: q.type, rank: q.rank, closed: q.closed, half: q.half, shoulder: q.sh, lane: q.lane, surface: q.surf, lift: q.lift, n: q.n, ds: q.ds, len: q.len, bridges: q.bridges, joins: J(q), x: k(q.X, 4), y: k(q.Y, 4), z: k(q.Z, 4), tx: k(q.TX, 6), tz: k(q.TZ, 6), kap: k(q.KAP, 7), bank: k(q.BANK, 6), bridge: Array.from(q.BR) })))));
}

/* ---------- расстановка: 9 чисел f32 на предмет ---------- */
{
  const n = L.types.reduce((a, t) => a + t.list.length, 0), F = new Float32Array(n * 9), types = [], fixed = []; let k = 0;
  for (const t of L.types) { types.push({ file: fileOf(t) + '.glb', id: t.id, seed: t.seed, over: t.over, cls: t.cls, lod: t.lod, start: k, count: t.list.length }); for (const o of t.list) { if (o.fix !== undefined) fixed.push(k); F.set([o.x, o.y, o.z, o.ry, ...(Array.isArray(o.s) ? o.s : [o.s, o.s, o.s]), o.pitch || 0, o.tint ?? 1], k++ * 9); } }
  put('fixed.json', Buffer.from(JSON.stringify(fixed)));   // предметы владельца: на новой ровной земле они идут за ней, остальные нет, см. edits.rs level()
  put('layout.bin', Buffer.from(F.buffer)); put('layout.json', Buffer.from(JSON.stringify({ fields: ['x', 'y', 'z', 'ry', 'sx', 'sy', 'sz', 'pitch', 'tint'], matrix: 'T(x,y,z) * RotY(ry) * RotZ(pitch) * S', count: n, types })));
  const seen = new WeakSet(), clean = (v, key) => { if (typeof v === 'function' || key === 'own' || key === 'child' || key === 'p') return undefined; if (ArrayBuffer.isView(v)) return Array.from(v); if (Array.isArray(v)) return v.map((e) => clean(e) ?? null); if (v && typeof v === 'object') { if (v.id && v.KAP) return v.id;   /* дорога: только её имя */ if (seen.has(v)) return undefined; seen.add(v); const o = {}; for (const q in v) { const c = clean(v[q], q); if (c !== undefined) o[q] = c; } seen.delete(v); return o; } return v; };
  const W = { size: M.SIZE, circles: L.circles, segs: L.segs, lamps: L.lamps, smokes: L.smokes, places: L.places, poles: L.poles, village: L.village, views: L.views, curves: L.curves, tracks: M.tracks, pads: M.pads, fauna: L.fauna, cars: E.cars };
  put('world.json', Buffer.from(JSON.stringify(clean(W)))); console.log('предметов', n, 'видов', types.length, 'правки карты', JSON.stringify(edits), 'кругов', L.circles.length, 'отрезков', L.segs.length, 'фонарей', L.lamps.length);
}
