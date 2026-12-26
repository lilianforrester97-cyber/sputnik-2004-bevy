// Звук: snd/pack.json -> WAV. node sound.mjs <ishodniki> <assets>
import fs from 'node:fs';
import path from 'node:path';
import { wav, adpcm } from './files.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p)), P = JSON.parse(fs.readFileSync(path.join(src, 'snd/pack.json'))), dir = path.join(out, 'audio');
const index = { rate: P.sr, engines: {}, shots: {}, rings: {} }; let n = 0;
const put = (f, c) => { const to = path.join(dir, f); fs.mkdirSync(path.dirname(to), { recursive: true }); fs.writeFileSync(to, wav(adpcm(c, P.st, P.ix), P.sr)); n++; return { file: f, samples: c.n }; };
for (const k in P.eng) index.engines[k] = P.eng[k].map((c) => ({ ref: c.ref, ...put(`engine/${k}-${Math.round(c.ref)}.wav`, c) }));   // ref: обороты, на которых записана петля
for (const k in P.shot) index.shots[k] = put(`shot/${k}.wav`, P.shot[k]);
for (const k in P.ring) index.rings[k] = put(`ring/${k}.wav`, P.ring[k]);
fs.writeFileSync(path.join(dir, 'index.json'), JSON.stringify(index, null, 1));
fs.copyFileSync(path.join(src, 'snd/ЗВУКИ.txt'), path.join(dir, 'AUTHORS.txt'));   // авторов записей нужно указывать
console.log('звук: файлов', n);
