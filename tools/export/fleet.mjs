// Эталон трафика, стоящих машин, прицепов и зверей. node fleet.mjs <ishodniki> <папка golden>
// Math.random подменён на K.Rand с известным зерном: порядок обращений к случайности сверяется по состоянию генератора.
import fs from 'node:fs';
import path from 'node:path';
import { load, world, CORE } from './game.mjs';

// CarView рисует номера и блики на холсте, в node вместо него пустышка
const ctx = new Proxy({}, { get: (t, k) => (k === 'measureText' ? () => ({ width: 10 }) : k === 'createRadialGradient' ? () => ({ addColorStop() {} }) : () => {}), set: () => true }); globalThis.document = { createElement: () => ({ getContext: () => ctx, width: 0, height: 0 }) };
const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), X = await load(src, CORE + " export { Car, Colliders, touch } from './car.js'; export { Fleet } from './fleet.js'; export { Fauna, KIND } from './fauna.js'; export * as THREE from 'three'; export { U } from './glsl.js';", path.join(out, '../.export'));
const { M, L, E } = world(X, src), K = globalThis.K, { THREE, Fleet, Car } = X, dt = 1 / 60, models = JSON.parse(fs.readFileSync(path.join(src, 'cars3/out/models.json'), 'utf8'));
const r5 = (v) => Math.round(v * 1e5) / 1e5, put = (f, o) => { const s = JSON.stringify(o, (k, v) => (typeof v === 'number' ? r5(v) : v)); fs.writeFileSync(path.join(out, f), s); console.log(f, Math.round(s.length / 1000), 'КБ'); };
// three.js берёт Math.random на имена объектов: эти вызовы к игре не относятся и ряд не сдвигают
let dice = new K.Rand('fleet'); Math.random = () => (/generateUUID/.test(new Error().stack) ? 0.5 : dice.next()); const seed = () => dice.s >>> 0;
const col = new X.Colliders(L), scene = new THREE.Scene();

/* звери рождаются раньше, чем встанут машины. Сетки не строятся, вместо них имя кадра */
const kinds = Object.keys(X.KIND), names = new Map(); X.Fauna.prototype.geo = function (id, n, pose, lod, f) { const k = [id === 'eagle' ? -1 : kinds.indexOf(id), n, pose, lod, f].join('/'); if (!names.has(k)) { const g = new THREE.BufferGeometry(); g.key = k; names.set(k, g); } return names.get(k); }; X.Fauna.prototype.tidy = () => {};
const fauna = new X.Fauna(scene, M, L.fauna, col), born = fauna.all.map((o) => [kinds.indexOf(o.id), o.n, o.x, o.z, o.a, o.s, o.ph, o.t]);

/* ---------- стоящие ---------- */
const F = new Fleet({ scene, M, L, col, models, lite: false, quality: 'high' }), stood = (o) => [...o.p.toArray(), ...o.q.toArray(), o.tilt, o.twist, ...o.dirt, ...o.rings.flatMap((c) => [c.x, c.z, c.r, c.y])], hung = (o) => [...o.b.p.toArray(), ...o.b.q.toArray(), o.b.m, o.opt?.[0] ?? 0, ...o.dirt];
for (const _ of F.settle(false)) void _; for (const c of E.cars) F.park(c.id, c.x, c.z, c.yaw, c.paint ?? null, c.opt);
const still = { log: F.log, trailers: F.trailers.map(hung), parked: F.parked.map((o) => [o.id, ...stood(o)]), seed: seed() };

/* ---------- трафик ---------- */
const ids = Object.keys(F.P), row = (t) => (!t.live ? 0 : [ids.indexOf(t.P.id), t.rd.index, t.dir, t.s, t.v, t.off, ...t.p.toArray(), ...t.q.toArray(), t.horn, t.haz, t.stop, t.pitch, t.roll, t.lean, t.steer, t.rpm, t.spin0 ?? t.W[t.P.names[0]].spin, ...t.dirt, t.end, t.brake ? 1 : 0, ...(t.trail ? [t.trail.view.opt[0], ...t.trail.p.toArray(), ...t.trail.q.toArray()] : [])]);
const S = { wet: 0, snowCover: 0, rain: 0, fog: 0, night: 0, snow: 0, sunEl: 30, t: 0 }, none = { throttle: 0, brake: 0, steer: 0, hand: false };
const clear = (key) => { dice = new K.Rand(key); F.traffic = []; F.bags = {}; F.started = false; F.bt = undefined; F.blocks = undefined; F.held = undefined; };
// игрок на рельсах: место каждый кадр задано, удары его не сбивают, поэтому расхождение не копится
const rail = (key, road, s0, d, v, seconds, env = {}, live = true, every = 3) => {
  clear(key); F.want = 10; const car = new Car(M, col, F.P['bmw-e34-touring']), rd = M.byId[road], e = { ...S, ...env }, rows = []; let hit = 0, hits = 0; X.U.uWet.value = e.wet;
  for (let i = 0; i < seconds * 60; i++) { const a = rd.at(s0 + v * i * dt, d); car.stand(a.x, a.y, a.z, Math.atan2(-a.tz, a.tx)); car.v.copy(car.f).multiplyScalar(v); car.hit = 0; F.update(dt, e, car, live); hit = Math.max(hit, car.hit); if (car.hit) hits++; if (i % (every * 60) === every * 60 - 1) { rows.push([seed(), hit, hits, car.p.x, car.p.z, F.traffic.indexOf(F.near(car.p)), ...F.traffic.map(row)]); hit = 0; hits = 0; } }
  return { key, road, s0, d, v, seconds, every, env: { wet: e.wet, snowCover: e.snowCover, rain: e.rain, fog: e.fog, night: e.night }, live, rows };
};
const rails = [rail('trakt', 'trakt', 40, 1.78, 13, 300), rail('zator', 'trakt', 2500, 1.78, 0, 150, { wet: 0.7, rain: 0.6, night: 1, fog: 0.3 }), rail('navstrechu', 'trakt', 5200, -1.78, 9, 120, { snowCover: 0.8 }), rail('les', 'les', 60, 0, 6, 150, { wet: 0.4 }, false), rail('derevnya', 'lane', 40, 0, 3, 120)];

/* настоящая машина с прицепом по встречной полосе: удары о трафик в обе стороны */
const ram = () => {
  clear('tarany'); X.U.uWet.value = 0; const car = new Car(M, col, F.P.niva), t = new Car(M, col, F.P.mmz81021), rd = M.roads[0], rows = []; car.tow = t; t.car = car; car.place(1500, -1.78, 1);
  for (let i = 0; i < 60 * 60; i++) { const q = M.road(car.p.x, car.p.z, 0), v = car.v.length(), T = rd.at((q.i >= 0 ? q.s : M.nearest(car.p.x, car.p.z).s) + 6 + v * 0.6, -1.78), dx = T.x - car.p.x, dz = T.z - car.p.z, ang = Math.atan2(dx * car.r.x + dz * car.r.z, dx * car.f.x + dz * car.f.z); car.update(dt, { ...none, throttle: v < 16 ? 0.8 : 0, steer: K.clamp(ang * 2, -1, 1) }, S); F.update(dt, S, car); if (i % 30 === 29) rows.push([seed(), car.hit, ...car.p.toArray(), ...car.v.toArray(), ...t.p.toArray(), ...F.traffic.map(row)]); }
  return { rows };
};
const ramming = ram(), after = F.trailers.map(hung);

/* ---------- пересадка, сцепка, толчок стоящего прицепа ---------- */
clear('peresadka'); F.want = 0; const steps = [], ride = { id: 'niva', paint: null, opt: null, dirt: [0.3, 0.2] }, car = new Car(M, col, F.P.niva), note = (k, more = {}) => steps.push({ k, id: ride.id, car: [...car.p.toArray(), ...car.q.toArray(), ...car.v.toArray(), ...car.w.toArray()], trailers: F.trailers.map(hung), n: F.parked.length, ...more });
const go = (seconds, inp) => { for (let i = 0; i < seconds * 60; i++) { car.update(dt, { ...none, ...inp }, S); F.update(dt, S, car); } }, near = () => { const o = F.beside(car); return o ? F.parked.indexOf(o) : -1; }, reach = () => { const o = F.reach(car); return o ? F.trailers.indexOf(o) : -1; };
const swap = () => { const o = F.beside(car), old = { ...ride, x: car.p.x, z: car.p.z, yaw: Math.atan2(-car.f.z, car.f.x) }; if (car.tow) F.unhitch(car); F.lift(o); const left = F.park(old.id, old.x, old.z, old.yaw, old.paint, old.opt); F.smear(left, old.dirt); Object.assign(ride, { id: o.id, paint: o.paint, opt: o.opt, dirt: o.dirt }); car.tow = null; car.setup(F.P[o.id]); car.stand(o.p.x, o.p.y, o.p.z, o.yaw); car.q.copy(o.q); car.axes(); return left; };
{ // первый прицеп (дрова) на тракт, шаром к его дышлу, прицепить, проехать, отцепить
  const o = F.trailers[0], b = o.b, A = M.roads[0].at(1500, 1.78); b.stand(A.x, A.y, A.z, Math.atan2(-A.tz, A.tx)); const a = b.arm(...o.P.ball, new THREE.Vector3()).add(b.p), yaw = Math.atan2(-b.f.z, b.f.x), k = -car.P.hitch[0] + car.P.ox + 0.4; car.stand(a.x + Math.cos(yaw) * k, M.drive(a.x + Math.cos(yaw) * k, a.z - Math.sin(yaw) * k, {}).h, a.z - Math.sin(yaw) * k, yaw); note('встал', { near: near(), reach: reach() });
  F.hitch(car, o); go(4, { throttle: 0.4, steer: 0.02 }); note('с прицепом', { reach: reach() }); go(3, { brake: 1 }); note('стоп'); F.unhitch(car); go(4, { throttle: 0.3 }); note('отцепил'); go(5, { brake: 0.6 }); note('назад', { near: near(), reach: reach() });
}
{ // пересесть у АЗС и обратно
  const o = F.parked[2]; car.stand(o.p.x + 3.2, o.p.y, o.p.z + 0.5, o.yaw); go(1, {}); note('рядом', { near: near() }); let l = swap(); note('пересел', { left: [l.id, ...stood(l)] }); go(2, { throttle: 0.2 }); note('поехал', { near: near() }); go(2, { brake: 1 }); if (near() >= 0) { l = swap(); note('обратно', { left: [l.id, ...stood(l)] }); }
}
{ // въехать в стоящий прицеп
  const b = F.trailers[2].b, yaw = Math.atan2(-b.f.z, b.f.x); car.stand(b.p.x - Math.cos(yaw) * 7, M.drive(b.p.x - Math.cos(yaw) * 7, b.p.z + Math.sin(yaw) * 7, {}).h, b.p.z + Math.sin(yaw) * 7, yaw); go(3, { throttle: 1 }); note('толкнул'); go(4, {}); note('прокатился');
}
// прицеп остался на тракте: трафик его объезжает
const around = rail('obezd', 'trakt', 1420, 14, 0, 120);
put('fleet.json', { ids, still, rails, ram: ramming, after, steps, around });

/* ---------- звери: машина объезжает стада кругами ---------- */
{
  const at = [[2, 12, 9], [6, 5, 7], [24, 14, 8], [31, 10, 10], [34, 3, 7], [35, 6, 3], [4, 8, 9], [43, 11, 6]], rows = [], c = { p: new THREE.Vector3(), v: new THREE.Vector3() }, cam = { position: new THREE.Vector3() };
  at.forEach(([h, r, v], leg) => { const q = L.fauna.herds[h]; for (let i = 0; i < 40 * 60; i++) { const a = v / r * i * dt; c.p.set(q.x + Math.cos(a) * r, 0, q.z + Math.sin(a) * r); c.v.set(-Math.sin(a) * v, 0, Math.cos(a) * v); cam.position.set(c.p.x + 6, 3, c.p.z); fauna.update(dt, c, cam); if (i % 600 === 599) rows.push([leg, fauna.all.map((o) => (o.mesh.visible ? [o.x, o.z, o.a, o.t, o.ph, o.fear, o.go ? 1 : 0, o.pose, o.mesh.geometry.key, o.mesh.position.y, o.mesh.rotation.y, o.mesh.rotation.z] : 0)), fauna.birds.map((b) => [...b.m.position.toArray(), b.m.rotation.x, b.m.rotation.y, b.ph, b.m.geometry.key])]); } });
  put('fauna.json', { kinds, born, at, seconds: 40, rows: rows.map(([leg, all, birds]) => [leg, all.map((o) => (o ? [...o.slice(0, 8).map((v) => +v.toFixed(4)), o[8], ...o.slice(9).map((v) => +v.toFixed(4))] : 0)), birds]) });
}
