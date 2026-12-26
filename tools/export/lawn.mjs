// Эталон травы: сколько кустов в квадрате и где они. node lawn.mjs <ishodniki> <папка golden>
import fs from 'node:fs';
import path from 'node:path';
import { load, world, CORE } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p));
const X = await load(src, CORE + " export { Lawn } from './lawn.js';", path.join(out, '../.export')), { M, L } = world(X, src);
const kinds = [4, 3, 2, 2, 1].flatMap((n, gi) => Array.from({ length: n }, () => ({ gi, s: [1, 0.9, 0.9, 0.8, 1.3][gi] }))), card = [0, 1, 2, 3, 0];
const lawn = new X.Lawn(M, { floors: L.floors || [], S: 12, dens: 1.5, cap: 6500, keep: L.keep.map((k) => ({ x: k.x, z: k.z, r: k.r })), kinds }), rows = [];
const at = [[129, -4], [3, -14], [4, -14], [-28, -17], [60, 40], [100, 30], [-120, -60], [0, 5], [-60, 20], [150, -100]];
for (const [i, j] of at) for (const dense of [false, true]) {
  if (dense && rows.length > 9) continue; const c = lawn.cell(i, j, dense), some = [];
  for (let q = 0; q < c.n; q += 7) { const m = c.m.subarray(q * 16, q * 16 + 16); some.push([card[kinds[c.id[q]].gi], m[12], m[13], m[14], m[0], m[8], m[5], c.t[q]]); }
  rows.push({ i, j, dense, n: c.n, some });
}
fs.writeFileSync(path.join(out, 'lawn.json'), JSON.stringify(rows)); console.log(rows.map((r) => `${r.i},${r.j}${r.dense ? ' густо' : ''}: ${r.n}`).join('; '));
