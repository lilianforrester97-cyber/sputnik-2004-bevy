// Облака (5 видов), облачная шапка и 8 дальних гряд из нынешнего неба: assets/world/sky.glb. node skymodels.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { load } from './game.mjs';
import { glb, weld } from './glb.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p));
globalThis.location ||= { search: '', hash: '' }; globalThis.window ||= globalThis;
const X = await load(src, "export { Sky } from './sky.js'; export { Scene } from 'three';", path.join(out, '../.export')), scene = new X.Scene(), sky = new X.Sky(scene, {});
const f32 = (a, n = 3) => ({ data: Float32Array.from({ length: a.count * n }, (_, i) => a.array[Math.floor(i / n) * a.itemSize + (i % n)]), size: n });
const u8 = (a) => ({ data: Uint8Array.from({ length: a.count * 4 }, (_, i) => (i % 4 === 3 ? 255 : Math.round([a.getX(i >> 2), a.getY(i >> 2), a.getZ(i >> 2)][i % 4] * 255))), size: 4, norm: true });
const kinds = [...new Set(sky.clouds.map((q) => q.m))], hills = scene.children.filter((o) => o.isMesh && o.geometry.getAttribute('aS'));
const range = (m, i) => {
  const g = m.geometry, t = m.material.uniforms.uTint.value;
  return { name: 'range' + i, node: { translation: m.position.toArray(), rotation: m.quaternion.toArray(), scale: m.scale.toArray(), extras: { tint: [t.x, t.y, t.z, t.w] } }, prims: [weld({ POSITION: f32(g.getAttribute('position')), NORMAL: f32(g.getAttribute('aS')), COLOR_0: u8(g.getAttribute('color')) })] };
};
const meshes = [
  ...kinds.map((m, i) => ({ name: 'cloud' + i, prims: [weld({ POSITION: f32(m.geometry.getAttribute('position')) })] })),
  { name: 'cap', prims: [weld({ POSITION: f32(sky.caps.geometry.getAttribute('position')) })] },
  ...hills.map(range),
];
fs.writeFileSync(path.join(out, 'world/sky.glb'), glb(meshes));
console.log('sky.glb', meshes.map((m) => m.name + ' ' + m.prims[0].index.length / 3).join(', '), 'ширина шапки', 1500 / sky.capAt[0][3]);
