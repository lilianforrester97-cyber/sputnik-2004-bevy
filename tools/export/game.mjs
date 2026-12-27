// Загружает код игры в node без браузера и повторяет начало boot() из main.js до места, где мир готов.
import { pathToFileURL } from 'node:url';
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';

const L1 = ['rob', 'kim', 'floki', 'bob', 'elena', 'nina', 'kira', 'joe', 'nick', 'sofia'], L3 = ['bob', 'elena', 'floki', 'joe', 'kim', 'kira', 'nick', 'nina', 'sofia'];
const from = (src, p) => import(pathToFileURL(path.join(src, p)));

// тексты набора и генераторов, в том же порядке, что в game/build.mjs
export async function scripts(src) {
  const [a, b, c] = await Promise.all([from(src, 'loc1/kit/build.mjs'), from(src, 'alt2/kit/build.mjs'), from(src, 'alt3/kit/build.mjs')]);
  return [fs.readFileSync(path.join(src, 'loc1/kit/kit.js'), 'utf8'), ...L1.flatMap((w) => [a.wrap(w), b.wrap(w)]), b.wrap('zveri'), ...L3.map(c.wrap)];
}

// code: какие части игры нужны. tmp: своя папка для собранного файла
export async function load(src, code, tmp) {
  for (const s of await scripts(src)) vm.runInThisContext(s);
  const { build } = await from(src, 'web/node_modules/esbuild/lib/main.js'), out = path.join(tmp, `bundle-${Math.random().toString(36).slice(2)}.mjs`);
  fs.mkdirSync(tmp, { recursive: true });
  await build({ stdin: { contents: code, resolveDir: path.join(src, 'game/src'), loader: 'js' }, bundle: true, format: 'esm', platform: 'node', outfile: out, nodePaths: [path.join(src, 'web/node_modules')], logLevel: 'error' });
  try { return await import(pathToFileURL(out)); } finally { fs.unlinkSync(out); }
}
export const CORE = "export * from './map.js'; export * from './layout.js'; export { applyEdits, floorAt } from './edits.js'; export { work, adopt } from './jobs.js'; export { leavesOf, tilesOf, meshOf, packLeaves } from './relief.js';";

/** карта и расстановка с правками владельца. Густота 1 = качество «высокое». karta: другие правки вместо них */
export function world(X, src, { mesh = true, log = () => {}, karta = null } = {}) {
  const say = console.log; console.log = () => {};
  try {
    const M = X.buildMap(), L = X.buildLayout(M, () => {}, 1);
    for (const h of L.places) if (h.a) { const s = h.d < 0 ? 1 : -1; L.lamps.push({ x: h.a.x - h.a.tz * 5.2 * s, y: h.y + 1.9, z: h.a.z + h.a.tx * 5.2 * s, k: 0.42 }); }
    const E = karta || JSON.parse(fs.readFileSync(path.join(src, 'game/karta.json'), 'utf8')), edits = X.applyEdits(M, L, E); let leaves = null;
    if (mesh) {
      leaves = X.leavesOf(M, 1); X.meshOf(M, leaves);
      // тот же проход по высотам, что в boot() после готовности рельефа
      for (const t of L.types) for (const o of t.list) {
        if (o.fix !== undefined) { o.y = X.floorAt(M, o.x, o.z) + o.fix; continue; }
        const r = M.road(o.x, o.z); if (r.i >= 0 && r.e < 0.6) continue;
        const g = M.ground(o.x, o.z); if (Math.abs(o.y - g) < 2.6) o.y += M.mesh(o.x, o.z) - g;
      }
    }
    return { M, L, E, edits, leaves };
  } finally { console.log = say; log('мир готов'); }
}

const hash8 = (s) => { let h = 2166136261; for (const c of Buffer.from(s)) h = Math.imul(h ^ c, 16777619); return (h >>> 0).toString(16).padStart(8, '0'); };
export const fileOf = (t) => `${t.id}-${t.seed}` + (t.over && Object.keys(t.over).length ? '-' + hash8(JSON.stringify(t.over)) : '');
