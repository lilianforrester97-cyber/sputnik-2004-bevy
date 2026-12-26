// Исходные числа карты из map.js: опорные точки дорог, долины, рощи. node mapdef.mjs <ishodniki> <файл json>
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { load } from './game.mjs';
const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), X = await load(src, "export { TYPES, ROADS, SPOTS, GROVES, GORGES, VILLAGE, LAKE, FORD, SIZE } from './map.js';", path.join(path.dirname(out), '../../../.export'));
const text = fs.readFileSync(path.join(src, 'game/src/map.js'), 'utf8'), corr = vm.runInNewContext('(' + text.match(/const CORR = (\[[\s\S]*?\n\]);/)[1] + ')');
const roads = X.ROADS.map((r) => ({ ...r, from: r.from && { road: r.from[0], x: r.from[1], z: r.from[2], through: r.from[3] === 'through' }, to: r.to && { road: r.to[0], x: r.to[1], z: r.to[2], through: r.to[3] === 'through' } }));
fs.writeFileSync(out, JSON.stringify({ types: X.TYPES, corr, gorges: X.GORGES, village: X.VILLAGE, spots: X.SPOTS, groves: X.GROVES, roads })); console.log('дорог', roads.length, 'долин', corr.length, 'байт', fs.statSync(out).size);
