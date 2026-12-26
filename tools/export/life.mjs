// Мелкая жизнь новых мест: ручей по уступам, костры, тросы парома, рыба; провода ЛЭП и огни второй деревни. Пишет assets/world/life.glb. node life.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load, world, CORE } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p));
globalThis.location ||= { search: '', hash: '' }; globalThis.window ||= globalThis;
const X = await load(src, CORE + " export { Scene, Group } from 'three'; export { Brook } from './brook.js'; export { buildFar } from './far.js';", path.join(out, '../.export')), { M, L } = world(X, src), scene = new X.Scene();
const extra = L.fauna.extra || { fires: [], cables: [], jumps: [] }, near = new X.Group(), brook = new X.Brook(near, M, extra), far = X.buildFar(scene, M), f32 = (a, n) => ({ data: Float32Array.from(a.array.length === a.count * n ? a.array : Array.from({ length: a.count * n }, (_, i) => a.getComponent(Math.floor(i / n), i % n))), size: n });
const all = (g) => { const l = []; g.traverse((o) => { if (o.isLineSegments) l.push(o); }); return l; }, lines = [...all(near), ...all(scene)]; const meshes = [], line = (name, o) => o && meshes.push({ name, prims: [{ attrs: { POSITION: f32(o.geometry.attributes.position, 3) }, mode: 1 }] });
if (brook.water) { const g = brook.water.geometry; meshes.push({ name: 'brook', prims: [weld({ POSITION: f32(g.attributes.position, 3), _AF: f32(g.attributes.aF, 4) }, Uint32Array.from(g.index.array))] }); }
line('cables', all(near)[0]); line('wires', all(scene)[0]);
if (brook.jumps.length) { const g = brook.jumps[0].m.geometry, a = g.attributes, u8 = (q) => ({ data: Uint8Array.from(q.array), size: 4, norm: true }); meshes.push({ name: 'fish', prims: [weld({ POSITION: f32(a.position, 3), COLOR_0: u8(a.color), _AX: u8(a.aX), ...(a.aU ? { TEXCOORD_0: { data: Float32Array.from(a.aU.array, (v) => v / 1024), size: 2 } } : {}) }, g.index ? Uint32Array.from(g.index.array) : undefined)] }); }
const p = far.lights.geometry.attributes, G = far.glider, lights = Array.from({ length: p.position.count }, (_, i) => [p.position.getX(i), p.position.getY(i), p.position.getZ(i), p.aL.getX(i), p.aL.getY(i)]);
const about = { fires: extra.fires.map((f) => [f.x, f.y, f.z, f.k]), jumps: extra.jumps.map((j) => [j.x, j.y, j.z]), brook: brook.at, lights, glider: [G.x, G.y, G.z] };
fs.writeFileSync(path.join(out, 'world/life.glb'), glb(meshes)); fs.writeFileSync(path.join(out, 'world/life.json'), JSON.stringify(about));
console.log(meshes.map((m) => `${m.name} ${m.prims[0].attrs.POSITION.data.length / 3}`).join(', '), 'костров', about.fires.length, 'рыб', about.jumps.length, 'огней', lights.length, 'линий найдено', lines.length);
