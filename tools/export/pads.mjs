// Эталон ровной земли: вся карта строится заново с правками владельца и новыми поверх них, как после перезапуска браузерной игры.
// node pads.mjs <ishodniki> <папка golden>. Rust получает готовую карту и только новые правки, а выйти должно то же самое.
import fs from 'node:fs';
import path from 'node:path';
import { load, world, CORE } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), X = await load(src, CORE + " export { boundsOf, scaleOf } from './edits.js';", path.join(out, '../.export')), K = globalThis.K;
const E = JSON.parse(fs.readFileSync(path.join(src, 'game/karta.json'), 'utf8')), M0 = X.buildMap(), r3 = (v) => Math.round(v * 1000) / 1000, r6 = (v) => Math.round(v * 1e6) / 1e6, cm = (v) => +v.toFixed(2);

/* новые места: склон в лесу, у дороги, рядом с предметами владельца, на краю карты */
const used = E.items.flatMap((q) => (q.to ? [q.to] : [])), R = new K.Rand('pads'), slope = (x, z) => Math.hypot(M0.ground(x + 6, z) - M0.ground(x - 6, z), M0.ground(x, z + 6) - M0.ground(x, z - 6)) / 12;
const find = (ok) => { for (let i = 0; i < 1e5; i++) { const x = r3(R.f(-2000, 2000)), z = r3(R.f(-1300, 1300)), q = M0.road(x, z), e = q.i >= 0 ? q.e : 1e9; if (X.shore(x, z) > 30 && ok(x, z, e, slope(x, z), Math.min(...used.map((t) => Math.hypot(t[0] - x, t[1] - z))))) { used.push([x, z]); return [x, z]; } } throw new Error('не нашлось места'); };
const add = (id, [x, z], ry, s = 1) => ({ id, add: 1, seed: 1, cls: 'big', to: [x, z, 0.07, ry, s, 0], pad: 1, col: [] });
const news = [add('house_porch', find((x, z, e, s, u) => e > 90 && s > 0.3 && s < 0.45 && u > 300), 0.6), add('ail', find((x, z, e, s, u) => e > 7 && e < 9 && s > 0.12 && u > 200), 1.1, 1.3), add('house_porch', find((x, z, e, s, u) => e > 12 && s > 0.1 && u > 9 && u < 14), -0.8)];
const its = (id, x, z) => { const q = E.items.find((q) => q.id === id && q.pad && Math.abs(q.to[0] - x) < 0.01 && Math.abs(q.to[1] - z) < 0.01); if (!q) throw new Error('нет у владельца ' + id); return q; }, at = (q) => ({ id: q.id, at: [cm(q.to[0]), cm(q.to[1])] });
const move = its('house_veranda', 543.519, 911.426), del = its('banya', -330.739, -287.434), off = its('club', -566.335, -838.311), to = [...move.to]; [to[0], to[1]] = find((x, z, e, s, u) => e > 30 && s > 0.15 && s < 0.4 && u > 200);

// то, что получит Rust: место у перенесённой есть, слова про землю нет, она едет вместе с домом
const karta = { v: 1, items: [...news, { ...at(move), to }, { ...at(del), del: 1 }, { ...at(off), to: off.to, pad: 0 }], clear: [] };
const all = E.items.filter((q) => !(q === del && q.add)).map((q) => (q === move ? { ...q, to } : q === del ? { id: q.id, at: q.at, del: 1 } : q === off ? { ...q, pad: 0 } : q));
const { M, L, leaves } = world(X, src, { karta: { ...E, items: [...all, ...news] } }), O = {};

const fresh = [...news.map((q) => q.to), to].map((t) => [t[0], t[1]]), gone = [move, del, off].map((q) => [q.to[0], q.to[1]]), ends = (l, i, j) => { const s = 512 / 2 ** l; return [-4096 + i * s, -4096 + j * s, s]; }, B = 64, inside = (x, z, s = 0) => [...fresh, ...gone].some(([a, b]) => x + s > a - B && x < a + B && z + s > b - B && z < b + B);
const points = [...fresh, ...gone].map(([x, z]) => Array.from({ length: 400 }, () => { const a = R.f(0, 6.2832), d = R.f(0, 1) * R.f(0, 60), u = r3(x + Math.cos(a) * d), v = r3(z + Math.sin(a) * d); M.drive(u, v, O); return [u, v, r6(M.ground(u, v)), r6(M.mesh(u, v)), r6(O.h), O.type]; }));
const cells = [...leaves.values()].filter(([l, i, j]) => { const [x, z, s] = ends(l, i, j); return inside(x, z, s); }).map(([l, i, j, e]) => [l, i, j, e.reduce((a, v, k) => a + (v ? 1 << k : 0), 0)]);
const things = L.types.flatMap((t) => t.list.filter((o) => [...fresh, ...gone].some(([x, z]) => Math.hypot(o.x - x, o.z - z) < 90)).map((o) => [t.id, r6(o.x), r6(o.z), r6(o.y), o.fix === undefined ? 0 : 1]));
// сетка вокруг новых мест: вершины один раз, треугольники номерами
const verts = new Map(), tris = [];
for (const t of X.tilesOf(M, leaves)) for (let i = 0; i < t.p.length; i += 9) {
  const mx = (t.p[i] + t.p[i + 3] + t.p[i + 6]) / 3, mz = (t.p[i + 2] + t.p[i + 5] + t.p[i + 8]) / 3; if (!inside(mx, mz)) continue;
  tris.push([0, 1, 2].map((k) => { const p = i / 3 + k, key = t.p[p * 3] + '/' + t.p[p * 3 + 2]; if (!verts.has(key)) verts.set(key, [verts.size, [t.p[p * 3], r6(t.p[p * 3 + 1]), t.p[p * 3 + 2], ...t.c.subarray(p * 4, p * 4 + 3), ...t.x.subarray(p * 4, p * 4 + 4), ...t.n.subarray(p * 4, p * 4 + 4)]]); return verts.get(key)[0]; }));
}
const s = JSON.stringify({ karta, fresh, gone, box: B, leaves: leaves.size, points, cells, things, verts: [...verts.values()].map((v) => v[1]), tris }); fs.writeFileSync(path.join(out, 'pads.json'), s);
console.log('pads.json', Math.round(s.length / 1000), 'КБ, новые места', JSON.stringify(fresh), 'клеток', cells.length, 'треугольников', tris.length, 'предметов рядом', things.length, 'из них у владельца', things.filter((t) => t[4]).length, 'площадок', M.pads.length);
