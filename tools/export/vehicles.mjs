// 18 машин и прицеп: cars3/out/models.json -> GLB, паспорта -> JSON. node vehicles.mjs <ishodniki> <assets>
// Оси как в игре: x вперёд, y вверх, z вправо. Узел = подвижная группа (body, wheel, wipL ...), варианты комплектации лежат отдельными узлами.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { load } from './game.mjs';
import { glb } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'vehicles'); fs.mkdirSync(dir, { recursive: true });
const X = await load(src, "export { passport, LIST, COLORS } from './garage.js';", path.join(out, '../.export')), models = JSON.parse(fs.readFileSync(path.join(src, 'cars3/out/models.json'), 'utf8'));
// таблица материалов в car.js не экспортируется, берём её из текста: [цвет, блеск, вид]
const MAT = vm.runInNewContext('(' + fs.readFileSync(path.join(src, 'game/src/car.js'), 'utf8').match(/const MAT = (\{.*?\]\s*\});/s)[1] + ')');
const KIND = ['plain', 'paint', 'head', 'bulb', 'fog', 'red', 'amberL', 'amberR', 'reverse'], toLin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4), lin = (h) => { const n = typeof h === 'string' ? parseInt(h.replace('#', ''), 16) : h; return [n >> 16 & 255, n >> 8 & 255, n & 255].map((v) => toLin(v / 255)); };
const bytes = (s, A) => { const b = Uint8Array.from(Buffer.from(s, 'base64')); return new A(b.buffer); }, passports = {}; let skipped = new Set();
// глаз камеры на капоте: чуть впереди лобового стекла, как eye() в car.js
function eye(P, D, s) {
  if (P.hood) return P.hood; let lo = [0, 9], hi = [0, 0]; const lerp = (a, b, t) => a + (b - a) * t;
  for (const p of D.parts) if (p.m === 'Glass' && p.g === 'body') { const A = bytes(p.p, Int16Array), N = bytes(p.q, Int8Array); for (let i = 0; i < A.length; i += 3) if (N[i] > 32 && Math.abs(N[i + 2]) < 44) { const x = A[i] * s, y = A[i + 1] * s; if (y < lo[1]) lo = [x, y]; if (y > hi[1]) hi = [x, y]; } }
  return lo[1] > 8 ? [P.mid + P.L * 0.1, P.T * 0.85] : [lerp(lo[0], hi[0], 0.62) + 0.27, lerp(lo[1], hi[1], 0.62)];
}
for (const D of models) {
  const mats = [], ids = new Map(), groups = new Map(), scale = 1 / (D.scale || 10000);
  for (const p of D.parts) {
    const name = p.m === 'Lamp' ? p.part : p.m + p.side, m = MAT[name] || MAT[p.m]; if (!m) { skipped.add(D.meta.id + ':' + name); continue; }
    const key = MAT[name] ? name : p.m, glass = p.m === 'Glass' || p.m === 'LampGlass'; if (!ids.has(key)) { ids.set(key, mats.length); mats.push({ name: key, pbrMetallicRoughness: { baseColorFactor: [...lin((D.meta.colors || {})[p.m] ?? m[0]), glass ? m[2] : 1], metallicFactor: 0, roughnessFactor: 1 }, ...(glass ? { alphaMode: 'BLEND' } : {}), extras: { gloss: m[1], kind: glass ? 'glass' : KIND[m[2] || 0] } }); }
    const P = bytes(p.p, Int16Array), N = bytes(p.q, Int8Array), tone = p.c && bytes(p.c, Uint8Array), pos = new Float32Array(p.n * 3), nor = new Float32Array(p.n * 3), col = new Float32Array(p.n * 4);
    for (let i = 0; i < p.n; i++) { const a = N[i * 3], b = N[i * 3 + 1], c = N[i * 3 + 2], l = Math.hypot(a, b, c) || 1, t = tone ? tone[i] / 200 : 1; for (let q = 0; q < 3; q++) pos[i * 3 + q] = P[i * 3 + q] * scale; nor.set([a / l, b / l, c / l], i * 3); col.set([t, t, t, 1], i * 4); }
    if (!groups.has(p.g)) groups.set(p.g, []); groups.get(p.g).push({ attrs: { POSITION: { data: pos, size: 3 }, NORMAL: { data: nor, size: 3 }, COLOR_0: { data: col, size: 4 } }, material: ids.get(key) });
  }
  const { parts, ...rest } = D, { D: _, ...pass } = X.passport(D); void parts; void _;
  // wheels: имя -> [x вперёд, y влево, сторона, радиус, узел колеса]; options: варианты комплектации; pivot и axis в осях модели [вперёд, влево, вверх]
  passports[pass.id] = { ...pass, model: { wheels: D.wheels, rt: D.rt, wipe: D.wipe, steer: D.steer || {}, options: D.meta.options || [], plate: D.meta.plate, plates: D.meta.plates, paint: D.meta.paint } };
  passports[pass.id].eye = eye(pass, D, scale);
  const moving = { ...D.wipe, ...D.steer }, at = (g) => (moving[g]?.pivot ? { node: { translation: [moving[g].pivot[0], moving[g].pivot[2], -moving[g].pivot[1]] } } : {});
  fs.writeFileSync(path.join(dir, pass.id + '.glb'), glb([...groups].map(([name, prims]) => ({ name, prims, ...at(name) })), mats, { sputnik: rest }));
}
fs.writeFileSync(path.join(dir, 'passports.json'), JSON.stringify({ list: X.LIST, colors: X.COLORS, vehicles: passports }, null, 1));
console.log('машин', models.length, 'пропущено без материала:', [...skipped].join(' ') || 'нет');
