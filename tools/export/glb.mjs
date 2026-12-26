// Запись GLB без библиотек. Одинаковые вершины склеиваются, свои атрибуты начинаются с "_".
const CT = new Map([[Int8Array, 5120], [Uint8Array, 5121], [Int16Array, 5122], [Uint16Array, 5123], [Uint32Array, 5125], [Float32Array, 5126]]);
const TYPE = { 1: 'SCALAR', 2: 'VEC2', 3: 'VEC3', 4: 'VEC4' };

/** Склейка полностью одинаковых вершин. attrs: { ИМЯ: { data, size, norm } } */
export function weld(attrs, index) {
  const names = Object.keys(attrs), n = attrs.POSITION.data.length / attrs.POSITION.size;
  const views = names.map((k) => { const a = attrs[k]; return [new Uint8Array(a.data.buffer, a.data.byteOffset, a.data.byteLength), a.size * a.data.BYTES_PER_ELEMENT]; });
  const seen = new Map(), map = new Uint32Array(n), keep = [], width = views.reduce((s, v) => s + v[1], 0), key = Buffer.alloc(width);
  for (let i = 0; i < n; i++) {
    let o = 0; for (const [b, w] of views) for (let k = 0; k < w; k++) key[o++] = b[i * w + k];
    const s = key.latin1Slice(0, width); let j = seen.get(s);
    if (j === undefined) { j = keep.length; seen.set(s, j); keep.push(i); }
    map[i] = j;
  }
  const out = {};
  for (const k of names) { const a = attrs[k], d = new a.data.constructor(keep.length * a.size); keep.forEach((i, j) => { for (let q = 0; q < a.size; q++) d[j * a.size + q] = a.data[i * a.size + q]; }); out[k] = { ...a, data: d }; }
  const src = index || Uint32Array.from({ length: n }, (_, i) => i), I = keep.length < 65535 ? Uint16Array : Uint32Array;
  return { attrs: out, index: I.from(src, (i) => map[i]) };
}

/** meshes: [{ name, prims: [{ attrs, index, material, mode }], node }], materials: [{ name, png?: Buffer, ... }] */
export function glb(meshes, materials = [], extras) {
  const bin = [], views = [], acc = []; let off = 0;
  const align = () => { const pad = (4 - (off % 4)) % 4; if (pad) { bin.push(Buffer.alloc(pad)); off += pad; } };
  const view = (buf, target) => { align(); bin.push(buf); views.push({ buffer: 0, byteOffset: off, byteLength: buf.length, ...(target ? { target } : {}) }); off += buf.length; return views.length - 1; };
  const push = ({ data, size, norm }, target, minmax) => {
    if (target === 34962 && (data.BYTES_PER_ELEMENT * size) % 4) throw new Error('вершинный атрибут не кратен 4 байтам');
    const q = { bufferView: view(Buffer.from(data.buffer, data.byteOffset, data.byteLength), target), componentType: CT.get(data.constructor), count: data.length / size, type: TYPE[size] };
    if (norm) q.normalized = true;
    if (minmax) { q.min = Array(size).fill(Infinity); q.max = Array(size).fill(-Infinity); for (let i = 0; i < data.length; i++) { const k = i % size; q.min[k] = Math.min(q.min[k], data[i]); q.max[k] = Math.max(q.max[k], data[i]); } }
    acc.push(q); return acc.length - 1;
  };
  const images = [], textures = [];
  const mats = materials.map(({ png, ...o }) => { if (png) { images.push({ bufferView: view(png), mimeType: 'image/png' }); textures.push({ source: images.length - 1 }); o.pbrMetallicRoughness = { ...o.pbrMetallicRoughness, baseColorTexture: { index: textures.length - 1 } }; } return o; });
  const M = meshes.map((m) => ({ name: m.name, primitives: m.prims.map((p) => ({ attributes: Object.fromEntries(Object.entries(p.attrs).map(([k, a]) => [k, push(a, 34962, k === 'POSITION')])), ...(p.index ? { indices: push({ data: p.index, size: 1 }, 34963) } : {}), ...(p.material == null ? {} : { material: p.material }), ...(p.mode == null ? {} : { mode: p.mode }) })) }));
  const nodes = meshes.map((m, i) => ({ name: m.name, mesh: i, ...m.node }));
  const json = { asset: { version: '2.0', generator: 'sputnik export' }, scene: 0, scenes: [{ nodes: nodes.map((_, i) => i) }], nodes, meshes: M, accessors: acc, bufferViews: views, ...(mats.length ? { materials: mats } : {}), ...(images.length ? { images, textures } : {}), ...(extras ? { extras } : {}) };
  align(); json.buffers = [{ byteLength: off }];
  let js = Buffer.from(JSON.stringify(json)); js = Buffer.concat([js, Buffer.alloc((4 - (js.length % 4)) % 4, 0x20)]);
  const h = Buffer.alloc(20), b = Buffer.alloc(8);
  h.writeUInt32LE(0x46546C67, 0); h.writeUInt32LE(2, 4); h.writeUInt32LE(28 + js.length + off, 8); h.writeUInt32LE(js.length, 12); h.writeUInt32LE(0x4E4F534A, 16);
  b.writeUInt32LE(off, 0); b.writeUInt32LE(0x004E4942, 4);
  return Buffer.concat([h, js, b, ...bin]);
}
