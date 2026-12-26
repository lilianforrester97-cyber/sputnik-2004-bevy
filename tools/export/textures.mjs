// Нарисованные кодом текстуры -> PNG: кора, листва, асфальт, гравий, грунт, трещины. node textures.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load } from './game.mjs';
import { png } from './files.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'textures'); fs.mkdirSync(dir, { recursive: true });
const X = await load(src, "export { work } from './jobs.js'; export { BARK, LEAF, TILE, KINDS, SIZE } from './treetex.js';", path.join(out, '../.export')), info = { tree: { size: X.SIZE, bark: X.BARK, leaf: X.LEAF, metres: X.TILE, kinds: X.KINDS }, road: {} }; let n = 0;
const put = (f, d, w, h) => { fs.writeFileSync(path.join(dir, f + '.png'), png(d, w, h)); n++; };
// каналы плиток деревьев: R тон, G теплота, B и A наклон; это данные, а не цвет, читать линейно
[...X.BARK.map((b) => 'bark_' + b), ...X.LEAF.map((b) => 'leaf_' + b)].forEach((name, i) => put('tree/' + name, X.work('bark', i), X.SIZE, X.SIZE));
const road = (name, t) => { put(`road/${name}_color`, t.col, t.w, t.h); put(`road/${name}_normal`, t.nor, t.w, t.h); info.road[name] = Object.fromEntries(Object.entries(t).filter(([, v]) => typeof v === 'number')); };   // цвет в sRGB, у нормали в A высота
for (const [name, fn, ...args] of [['asphalt', 'asphalt', 3, 0.18], ['asphalt_old', 'asphalt', 5, 0.85], ['gravel', 'gravel', 2, 0.5], ['dirt', 'dirt', 1, 0.45, 0.15]]) road(name, X.work('tex', { fn, args }));
const m = X.work('marks'); m.cr.forEach((t, i) => road('crack' + i, t)); m.ph.forEach((t, i) => road('pothole' + i, t)); m.pt.forEach((t, i) => road('patch' + i, t));
fs.writeFileSync(path.join(dir, 'index.json'), JSON.stringify(info, null, 1)); console.log('текстур', n);
