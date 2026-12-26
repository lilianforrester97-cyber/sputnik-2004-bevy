// PNG и WAV без библиотек, и распаковка звука игры
import zlib from 'node:zlib';

/** RGBA, 8 бит на канал */
export function png(rgba, w, h) {
  const raw = Buffer.alloc((w * 4 + 1) * h), src = Buffer.from(rgba.buffer, rgba.byteOffset, rgba.byteLength);
  for (let y = 0; y < h; y++) src.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  const part = (t, d) => { const o = Buffer.alloc(12 + d.length); o.writeUInt32BE(d.length, 0); o.write(t, 4, 'latin1'); d.copy(o, 8); o.writeUInt32BE(zlib.crc32(o.subarray(4, 8 + d.length)) >>> 0, 8 + d.length); return o; };
  const H = Buffer.alloc(13); H.writeUInt32BE(w, 0); H.writeUInt32BE(h, 4); H[8] = 8; H[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', H), part('IDAT', zlib.deflateSync(raw, { level: 9 })), part('IEND', Buffer.alloc(0))]);
}

/** моно, 16 бит */
export function wav(i16, rate) {
  const h = Buffer.alloc(44), n = i16.length * 2;
  h.write('RIFF', 0); h.writeUInt32LE(36 + n, 4); h.write('WAVEfmt ', 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write('data', 36); h.writeUInt32LE(n, 40);
  return Buffer.concat([h, Buffer.from(i16.buffer, i16.byteOffset, i16.byteLength)]);
}

/** IMA ADPCM из snd/pack.json, тот же алгоритм, что dec() в snd/pack.mjs */
export function adpcm(c, st, ix) {
  const b = Buffer.from(c.d, 'base64'), z = new Int16Array(c.n); let [p, i] = c.s;
  for (let k = 0; k < c.n; k++) {
    const n = (b[k >> 1] >> ((k & 1) * 4)) & 15, s = st[i]; let q = s >> 3; if (n & 4) q += s; if (n & 2) q += s >> 1; if (n & 1) q += s >> 2;
    p = Math.max(-32768, Math.min(32767, n & 8 ? p - q : p + q)); i = Math.max(0, Math.min(88, i + ix[n & 7])); z[k] = p;
  }
  return z;
}
