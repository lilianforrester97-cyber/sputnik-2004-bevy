// Запекает генераторы моделей в GLB: один файл на вид и вариант, внутри ступени дальности.
// node models.mjs <ishodniki> <assets> [часть] [частей]
import fs from 'node:fs';
import path from 'node:path';
import { load, world, fileOf, CORE } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), part = +process.argv[4] || 0, parts = +process.argv[5] || 1;
const X = await load(src, CORE, path.join(out, '../.export')), { L } = world(X, src, { mesh: false });
const dir = path.join(out, 'models'), pics = path.join(out, 'textures/signs'); fs.mkdirSync(dir, { recursive: true });
const items = new Map(globalThis.K.items.map((d) => [d.id, d])), index = [];
const light = (t) => t.cls === 'tree' && !/deadpine|ribbon_larch/.test(t.id);    // те же исключения, что в world.js

const jobs = [...L.types];
// животные стоят не в L.types, а в стадах: по три варианта на вид
for (const id of new Set(L.fauna.herds.map((h) => h.id))) for (let seed = 1; seed <= 3; seed++) jobs.push({ id, seed, over: {}, cls: 'animal', lod: null });

jobs.forEach((t, i) => {
  if (i % parts !== part) return;
  const name = fileOf(t), tree = t.cls === 'tree', names = tree ? ['full', 'light', 'extra'] : ['lod0', 'lod1', 'lod2'];
  const R = X.work('pack', { id: t.id, seed: t.seed, over: t.over, lods: tree ? [0] : [0, 1, 2], light: light(t) ? [2, 4] : null });
  const mats = [{ name: 'prop', doubleSided: true, pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: 1 } }], faces = new Map();
  const meshes = R.map((r, k) => {
    const A = { POSITION: { data: r.pos, size: 3 }, COLOR_0: { data: r.col, size: 4, norm: true }, _AX: { data: r.ax, size: 4, norm: true } };
    if (r.uv) A.TEXCOORD_0 = { data: Float32Array.from(r.uv, (v) => v / 1024), size: 2 };   // в плитках коры и листвы
    const prims = r.pos.length ? [{ ...weld(A), material: 0 }] : [];
    for (const [face, P, uv] of r.tex) {
      if (!faces.has(face)) { const f = path.join(pics, `${name}-${face}.png`); faces.set(face, mats.length); mats.push({ name: 'pic:' + face, doubleSided: true, pbrMetallicRoughness: { baseColorFactor: [0.8, 0.86, 0.95, 1], metallicFactor: 0, roughnessFactor: 1 }, ...(fs.existsSync(f) ? { png: fs.readFileSync(f) } : {}) }); }
      prims.push({ ...weld({ POSITION: { data: P, size: 3 }, TEXCOORD_0: { data: Float32Array.from(uv, (v, q) => (q % 2 ? 1 - v : v)), size: 2 } }), material: faces.get(face) });   // в glTF ось V идёт сверху вниз
    }
    return { name: names[k], prims };
  });
  const d = items.get(t.id), info = { file: name + '.glb', id: t.id, name: d.name, kind: d.kind, author: d.author, seed: t.seed, over: t.over, cls: t.cls, lod: t.lod, height: R[0].h, radius: R[0].r, tris: R.map((r) => r.tris), parts: meshes.map((m) => m.prims.map((q) => mats[q.material].name)) };   // parts: из чего состоит каждая ступень, "prop" или "pic:картинка"
  fs.writeFileSync(path.join(dir, info.file), glb(meshes, mats, { sputnik: info })); index.push(info);
});
fs.writeFileSync(path.join(out, '../.export', `models-${part}.json`), JSON.stringify(index));   // export.mjs сложит части в models/index.json
console.log(`модели ${part + 1}/${parts}: файлов ${index.length}, треугольников ${index.reduce((a, q) => a + q.tris.reduce((x, y) => x + y, 0), 0)}`);
