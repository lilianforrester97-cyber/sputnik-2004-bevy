// Портреты дальних деревьев и картинки травы: те же, что снимает игра при запуске (imp.js, cards.js), но без видеокарты.
// Плюс лес на холмах вокруг карты и места, где трава не растёт. node cards.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load, world, fileOf, CORE } from './game.mjs';
import { png } from './files.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), dir = path.join(out, 'textures/cards'); fs.mkdirSync(dir, { recursive: true });
const X = await load(src, CORE + " export { raw } from './raw.js';", path.join(out, '../.export')), { L } = world(X, src, { mesh: false }), K = globalThis.K, G = 1 / 2.2;
const SUB = [[0.375, 0.125], [0.875, 0.375], [0.125, 0.625], [0.625, 0.875]];   // 4 выборки на точку, как MSAA

/** Снимок спереди: tris это {pos, col (0..1), lamp} по три вершины; кадр [x0, x1] x [y0, y1], сверху вниз */
function shoot(sheet, tx, ty, w, h, tri, x0, x1, y0, y1, back, backN) {
  const n = w * h * 4, z = new Float32Array(n).fill(-1e9), C = new Float32Array(n * 3), N = new Float32Array(n * 3), hit = new Uint8Array(n), sx = w / (x1 - x0), sy = h / (y1 - y0);
  for (const { p, c } of tri) {
    const a = p.map((v) => [(v[0] - x0) * sx, (y1 - v[1]) * sy, v[2]]), area = (a[1][0] - a[0][0]) * (a[2][1] - a[0][1]) - (a[2][0] - a[0][0]) * (a[1][1] - a[0][1]); if (Math.abs(area) < 1e-9) continue;
    const e1 = p[1].map((v, i) => v - p[0][i]), e2 = p[2].map((v, i) => v - p[0][i]); let m = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]; const l = Math.hypot(...m) || 1, s = m[2] < 0 ? -1 : 1; m = m.map((v) => ((v * s) / l) * 0.5 + 0.5);   // грань всегда смотрит в камеру
    const lx = Math.max(0, Math.floor(Math.min(a[0][0], a[1][0], a[2][0]))), hx = Math.min(w - 1, Math.ceil(Math.max(a[0][0], a[1][0], a[2][0]))), ly = Math.max(0, Math.floor(Math.min(a[0][1], a[1][1], a[2][1]))), hy = Math.min(h - 1, Math.ceil(Math.max(a[0][1], a[1][1], a[2][1])));
    for (let y = ly; y <= hy; y++) for (let x = lx; x <= hx; x++) for (let q = 0; q < 4; q++) {
      const X0 = x + SUB[q][0], Y0 = y + SUB[q][1], w1 = ((X0 - a[0][0]) * (a[2][1] - a[0][1]) - (a[2][0] - a[0][0]) * (Y0 - a[0][1])) / area, w2 = ((a[1][0] - a[0][0]) * (Y0 - a[0][1]) - (X0 - a[0][0]) * (a[1][1] - a[0][1])) / area, w0 = 1 - w1 - w2; if (w0 < 0 || w1 < 0 || w2 < 0) continue;
      const d = w0 * a[0][2] + w1 * a[1][2] + w2 * a[2][2], i = (y * w + x) * 4 + q; if (d <= z[i]) continue; z[i] = d; hit[i] = 1; for (let k = 0; k < 3; k++) { C[i * 3 + k] = Math.max(0, w0 * c[0][k] + w1 * c[1][k] + w2 * c[2][k]) ** G; N[i * 3 + k] = m[k]; }
    }
  }
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const o = ((ty + y) * sheet.w + tx + x) * 4, s = (y * w + x) * 4; let al = 0; const c = [0, 0, 0], v = [0, 0, 0];
    for (let q = 0; q < 4; q++) { const i = s + q; al += hit[i]; for (let k = 0; k < 3; k++) { c[k] += hit[i] ? C[i * 3 + k] : back[k]; v[k] += hit[i] ? N[i * 3 + k] : backN[k]; } }
    for (let k = 0; k < 3; k++) { sheet.c[o + k] = Math.round((c[k] / 4) * 255); sheet.n[o + k] = Math.round((v[k] / 4) * 255); } sheet.c[o + 3] = sheet.n[o + 3] = Math.round((al / 4) * 255);
  }
}
const sheet = (w, h) => ({ w, h, c: new Uint8Array(w * h * 4), n: new Uint8Array(w * h * 4) }), save = (f, s) => { fs.writeFileSync(path.join(dir, f + '_color.png'), png(s.c, s.w, s.h)); fs.writeFileSync(path.join(dir, f + '_normal.png'), png(s.n, s.w, s.h)); };
// массивы модели в треугольники: цвет линейный, умноженный на свою тень
const triangles = (r) => { const T = []; for (let i = 0; i < r.pos.length / 3; i += 3) T.push({ p: [0, 1, 2].map((j) => Array.from(r.pos.subarray((i + j) * 3, (i + j) * 3 + 3))), c: [0, 1, 2].map((j) => [0, 1, 2].map((k) => (r.col[(i + j) * 4 + k] / 255) * (r.ax[(i + j) * 4 + 2] / 255))) }); return T; };

/* 1. деревья: лист 16 x 4 плитки 128 x 256 */
const TW = 128, TH = 256, NX = 16, NY = 4, EX = 14, EY = 10, S = sheet(TW * NX, TH * NY), trees = {}, dark = [], gold = []; let n = 0;
for (const t of L.types) {
  if (t.cls !== 'tree' || n >= NX * NY) continue; const light = !/deadpine|ribbon_larch/.test(t.id), R = X.work('pack', { id: t.id, seed: t.seed, over: t.over, lods: [0], light: light ? [2, 4] : null }), g = R[Math.min(1, R.length - 1)], r = R[0].r, h = R[0].h;
  const avg = [0, 0, 0], count = g.pos.length / 3; for (let k = 0; k < count; k += 7) for (let q = 0; q < 3; q++) avg[q] += g.col[k * 4 + q] / 255; for (let q = 0; q < 3; q++) avg[q] = ((avg[q] / (count / 7)) * 0.8) ** G;
  const w = (2 * r * TW) / (TW - 2 * EX), H = (h * TH) / (TH - 2 * EY); shoot(S, (n % NX) * TW, Math.floor(n / NX) * TH, TW, TH, triangles(g), -w / 2, w / 2, h / 2 - H / 2, h / 2 + H / 2, avg, [0.5, 0.75, 0.75]);
  const pt = { tile: n++, w, h: H }; trees[fileOf(t) + '.glb'] = pt; if (/^(spruce|fir|cedar)$/.test(t.id)) dark.push([pt, h]); if (/^larch$/.test(t.id)) gold.push([pt, h]);
}
save('trees', S);

/* 2. холмы вокруг карты: место x, y, z, плитка; оттенок, ширина, высота, зеркало */
const fr = L.far, m = fr.length / 5, hills = new Float32Array(m * 8);
for (let i = 0; i < m; i++) { const e = i * 5, kind = (fr[e + 4] ? 0.7 : 0.2) > K.noise(fr[e], 1, fr[e + 2], 3) * 0.5 + 0.5, P = kind ? gold : dark, [p, h] = P[i % P.length], s = (17 * fr[e + 3]) / h; hills.set([fr[e], fr[e + 1] - 0.6, fr[e + 2], p.tile, 0.85 + 0.25 * K.noise(i, 2, 2, 5), p.w * s, p.h * s, i & 1 ? 1 : -1], i * 8); }
fs.writeFileSync(path.join(out, 'world/hills.bin'), Buffer.from(hills.buffer));

/* 3. трава: четыре плитки 256 x 256, в каждой три пучка */
const CARDS = ['meadow', 'drygrass', 'daisies', 'fireweed'], Q = sheet(1024, 256), grass = CARDS.map((id, i) => {
  const d = K.items.find((x) => x.id === id), F = [], r = new K.Rand('g' + id); let H = 0, W = 0.2;
  for (let k = 0; k < 3; k++) { const q = K.run(d, k + 1, 0), u = k - 1, dx = u * (id === 'fireweed' ? 0.24 : 0.22), dz = r.f(-0.06, 0.06), s = u ? r.f(0.66, 0.84) : 1; for (const f of q.mesh.f) { F.push({ ...f, v: f.v.map((v) => [v[0] * s + dx, v[1] * s, v[2] * s + dz]) }); for (const v of f.v) H = Math.max(H, v[1]); } }
  for (const f of F) for (const v of f.v) W = Math.max(W, Math.abs(v[0]) * 2.04); W = Math.min(W, 1.25);
  const c1 = (f) => (Array.isArray(f.c[0]) ? f.c[1] : f.c), avg = [0, 1, 2].map((q) => F.reduce((s, f) => s + c1(f)[q], 0) / F.length), mesh = new K.Mesh(new K.Rand('part')); mesh.f = F;
  shoot(Q, i * 256, 0, 256, 256, triangles(X.raw(mesh, d, null, null, 0)), -W / 2, W / 2, H / 2 - 0.01 - H * 0.51, H / 2 - 0.01 + H * 0.51, avg.map((v) => v ** G), [0.5, 0.75, 0.5]); return { id, w: W, h: H };
});
save('grass', Q);
fs.writeFileSync(path.join(out, 'world/cards.json'), JSON.stringify({ sheet: { nx: NX, ny: NY }, trees, grass, keep: L.keep.map((k) => [k.x, k.z, k.r]), floors: (L.floors || []).map((f) => Array.from(f)) }));
console.log('портретов', n, 'холмы', m, 'трава', grass.map((g) => `${g.id} ${g.w.toFixed(2)}x${g.h.toFixed(2)}`).join(', '), 'запретных мест', L.keep.length, 'полов', (L.floors || []).length);
