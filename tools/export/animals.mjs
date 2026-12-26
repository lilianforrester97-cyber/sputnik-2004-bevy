// Звери стад и орёл: у каждого облика свои позы и кадры, как в fauna.js. node animals.mjs <ishodniki> <assets>
// Файл models/animals/<вид>-<облик>.glb, сетки названы «поза/ступень/кадр». Позы: 0 пасётся или лежит, 1 идёт, 2 стоит, 3 бежит.
// В браузере кадры лепились на ходу, вблизи по 18 на цикл. Готовыми столько не увезти: ступень 0 есть только у стоящих, движение нарисовано ступенью 1.
import fs from 'node:fs';
import path from 'node:path';
import { load } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'models/animals'); fs.mkdirSync(dir, { recursive: true });
const X = await load(src, "export { work } from './jobs.js'; export { KIND } from './fauna.js';", path.join(out, '../.export')), mats = [{ name: 'prop', doubleSided: true, pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: 1 } }];
// [ступень, кадров]
const MOVE = [[1, 8], [2, 1]], REST = [[0, 1], [1, 4], [2, 1]], SOAR = [[1, 10]]; let files = 0, bytes = 0, tris = 0;
const save = (id, look, over, poses) => {
  const meshes = poses.flatMap(([n, pose, plan]) => plan.flatMap(([lod, steps]) => Array.from({ length: steps }, (_, f) => {
    const [r] = X.work('pack', { id, seed: 1, over: { ...over, pose, step: f / steps }, lods: [lod], light: null }), A = { POSITION: { data: r.pos, size: 3 }, COLOR_0: { data: r.col, size: 4, norm: true }, _AX: { data: r.ax, size: 4, norm: true } };
    if (r.uv) A.TEXCOORD_0 = { data: Float32Array.from(r.uv, (v) => v / 1024), size: 2 }; tris += r.tris; return { name: `${n}/${lod}/${f}`, prims: [{ ...weld(A), material: 0 }] };
  })));
  const b = glb(meshes, mats, { sputnik: { id, look, poses: poses.map((p) => p[1]) } }); fs.writeFileSync(path.join(dir, `${id}-${look}.glb`), b); files++; bytes += b.length;
};
for (const [id, k] of Object.entries(X.KIND)) k.looks.forEach((over, look) => save(id, look, over, (k.pose || ['пасётся', 'идёт', 'стоит']).map((p, n) => [n, p, n % 2 ? MOVE : REST])));
save('eagle', 0, {}, [[0, 'парит', SOAR]]);
console.log('звери: файлов', files, 'треугольников', tris, 'всего', Math.round(bytes / 1e6), 'МБ');
