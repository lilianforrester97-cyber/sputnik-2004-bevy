// Кусты для режима «Травинками»: двенадцать кустов, вблизи и вдали. node blades.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load, CORE } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), X = await load(src, CORE, path.join(out, '../.export'));
// порядок и зёрна как в world.js, class Grass; номер куста выбирает lawn.rs
const G = [['meadow', 4], ['drygrass', 3], ['daisies', 2], ['fireweed', 2], ['meadow', 1]], meshes = []; let tris = 0;
G.forEach(([id, n], gi) => { for (let v = 1; v <= n; v++) X.work('pack', { id, seed: v + gi * 10, over: {}, lods: [1, 2], light: null }).forEach((r, l) => {
  tris += r.tris; const A = { POSITION: { data: r.pos, size: 3 }, COLOR_0: { data: r.col, size: 4, norm: true }, _AX: { data: r.ax, size: 4, norm: true }, TEXCOORD_0: { data: r.uv ? Float32Array.from(r.uv, (q) => q / 1024) : new Float32Array(r.pos.length / 3 * 2), size: 2 } };
  meshes.push({ name: `${id}-${v + gi * 10}-${l}`, prims: [{ ...weld(A), material: 0 }] });
}); });
fs.writeFileSync(path.join(out, 'world/blades.glb'), glb(meshes, [{ name: 'prop', doubleSided: true, pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: 1 } }]));
console.log('кустов', meshes.length / 2, 'треугольников', tris);
