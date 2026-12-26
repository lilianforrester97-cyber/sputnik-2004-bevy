// Эталон неба и погоды: что выдаёт Sky.update нынешней игры. node sky.mjs <ishodniki> <папка>
import fs from 'node:fs';
import path from 'node:path';
import { load } from './game.mjs';

const [src, out] = process.argv.slice(2, 4).map((p) => path.resolve(p));
globalThis.location ||= { search: '', hash: '' }; globalThis.window ||= globalThis;
const X = await load(src, "export { Sky, ORDER } from './sky.js'; export { U } from './glsl.js'; export { Scene, DirectionalLight } from 'three';", path.join(out, '../.export')), K = globalThis.K, U = X.U;
U.uLook.value = 1;
const seeded = (key) => { const r = new K.Rand(key); Math.random = () => r.next(); };
const state = (o) => ({ t: 0, time: 7.2, weather: 'clear', weatherAuto: true, mode: 'play', windDir: [0.84, 0.54], wet: 0, snowCover: 0, night: 0, pud: 0, near: { forest: 0 }, cam: { dir: [0.6, 0, -0.8] }, ...o });
const a3 = (v) => [v.x, v.y, v.z], a4 = (v) => [v.x, v.y, v.z, v.w], num = (n) => U[n].value;
function row(sky, S) {
  const u = sky.dome.material.uniforms;
  return {
    time: S.time, t: S.t, weather: S.weather,
    sun_dir: a3(num('uSunDir')), sun: a3(num('uSunCol')), amb: a3(num('uAmb')), amb_g: a3(num('uAmbG')), top: a3(num('uSkyTop')), hor: a3(num('uSkyHor')), ss: a3(num('uSkySun')), glow: a3(num('uGlow')),
    k: [num('uHazeK'), num('uFogK'), num('uFogY'), num('uFogH'), num('uCloudSh'), num('uPud'), u.uCover.value, u.uSunOn.value, S.rain, S.snow, S.wind, S.cloud, S.fog, S.wet, S.snowCover, S.pud, S.flash, S.thunderIn, S.night, S.sunEl, S.bow, u.uAur.value],
    off: [num('uCloudOff').x, num('uCloudOff').y], wind: a4(num('uWind')), sway: a3(num('uSway')), moon: a3(u.uMoon.value), mood: S.mood.flat(),
    ma: u.uMA.value.map(a4), mb: u.uMB.value.map(a4), ja: a3(u.uJA.value), jb: a4(u.uJB.value),
    clouds: [0, 7, 40, 74].map((i) => { const q = sky.clouds[i]; return [q.x, q.y, q.z, q.s, q.ry, q.k]; }),
  };
}
const sun = new X.DirectionalLight(), at = (x) => ({ position: { x, y: 10, z: 0 } });
const make = (key) => { const s = new X.Sky(new X.Scene(), {}); U.uCloudOff.value.set(0, 0); U.uSway.value.set(0, 0, 0, 0); seeded(key); return s; };

// 1. сразу целевая погода
const still = [];
for (const weather of X.ORDER) for (const time of [0, 3.1, 5.5, 6.5, 7.2, 8, 10, 13, 16.6, 18.4, 19, 19.7, 21, 23.4]) {
  const sky = make('sky'), S = state({ weather, time, weatherAuto: false }); sky.fast = true; sky.update(S, 0, sun, at(120)); still.push(row(sky, S));
}
// 2. живой ход: 30 минут, день за 24 минуты, погода меняется сама
const live = [];
{
  const sky = make('sky-live'), S = state({}), dt = 0.05; sky.fast = true; sky.update(S, 0, sun, at(0)); sky.fast = false;
  for (let i = 0; i < 36000; i++) {
    S.t += dt; S.time = (S.time + dt * 24 / (24 * 60)) % 24; if (i === 30000) sky.call('stars'); if (i === 30400) sky.call('aurora');
    sky.update(S, dt, sun, at(i * 0.02)); if (i % 120 === 7) live.push(row(sky, S));
  }
}
// 3. гроза: молнии
const storm = [];
{
  const sky = make('sky-storm'), S = state({ weather: 'storm', weatherAuto: false, time: 15 }), dt = 1 / 60;
  for (let i = 0; i < 3600; i++) { S.t += dt; sky.update(S, dt, sun, at(0)); if (i % 20 === 0) storm.push(row(sky, S)); }
}
const caps = make('sky').capAt, text = JSON.stringify({ still, live, storm, caps });
fs.writeFileSync(path.join(out, 'sky.json'), text);
console.log('sky.json', Math.round(text.length / 1000), 'КБ', live.map((r) => r.weather).filter((w, i, l) => w !== l[i - 1]).join(' '), 'ширина шапки', 1500 / caps[0][3]);
