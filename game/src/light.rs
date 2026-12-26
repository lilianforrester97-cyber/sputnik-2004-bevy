//! Время суток и погода в кадре: ведёт небо из sputnik_core и раз в кадр пишет общий буфер для всех шейдеров.
use crate::{
    Mode,
    camera::{Eye, Shoot},
    drive::{Air, Player},
    look::Looks,
    option,
};
use bevy::{light::CascadeShadowConfigBuilder, prelude::*, render::storage::ShaderBuffer};
use sputnik_core::{
    kit::{clamp01, smooth},
    sky::{Look, Sky, Weather},
    vec::V3,
};

/// Длина `World` в assets/shaders/world.wesl, в vec4.
pub const ROWS: usize = 58;
/// Граница второй ступени деревьев и портретов на качестве «высокое».
pub const MID: f32 = 150.0;
pub const CARD: f32 = 200.0;
/// Подробность картинки: её меняют настройки и клавиши K и O.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Detail {
    /// радиус травы, м; 0 значит без травы
    pub grass: f32,
    /// очень густая трава вблизи
    pub thick: bool,
    /// сила размытия дали; 0 значит режим выключен
    pub blur: f32,
}
impl Default for Detail {
    fn default() -> Self {
        let blur = option("--blur").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        Detail { grass: option("--grass").and_then(|v| v.parse().ok()).unwrap_or(120.0), thick: option("--thick").is_some(), blur }
    }
}

pub struct LightPlugin;
impl Plugin for LightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Skies>().init_resource::<Detail>().init_resource::<Lamps>().add_systems(PreStartup, lamps).add_systems(Startup, sun).add_systems(Update, (keys, tick).chain().before(crate::drive::Blend)).add_systems(Update, nearest.before(write).after(Shoot)).add_systems(Update, write.in_set(Written).after(Shoot));
    }
}

/// К концу этого набора буфер света готов.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Written;

#[derive(Resource)]
pub struct Skies {
    pub sky: Sky,
    /// Минут на игровые сутки.
    pub day: f64,
    /// Время стоит: для сверочных кадров.
    pub still: bool,
    /// Сколько часов осталось домотать по клавише T.
    skip: f64,
    /// «Продвинутая графика».
    pub adv: bool,
}

impl Default for Skies {
    fn default() -> Self {
        let mut sky = Sky::new("play");
        let number = |k: &str| option(k).and_then(|v| v.parse::<f64>().ok());
        if let Some(t) = number("--time") {
            sky.env.time = t;
        }
        if let Some(w) = option("--weather").and_then(|v| Weather::by_id(&v)) {
            sky.env.weather = w;
            sky.env.auto = false;
        }
        let still = option("--shot").is_some();
        sky.env.auto &= !still;
        sky.update(0.0, Look::default());
        // дальше погода меняется плавно
        sky.fast = false;
        Skies { sky, day: 24.0, still, skip: 0.0, adv: true }
    }
}

/// Огни, которые светят на всё вокруг.
#[derive(Resource, Default)]
pub struct Lamps {
    /// (место и яркость, направление и дальний свет): 0 своя машина, 1 ближайшая чужая
    pub heads: [([f32; 4], [f32; 4]); 2],
    /// шесть ближних ламп и окон
    pub near: [[f32; 4]; 6],
    pub brake: [f32; 4],
    /// все лампы карты: место и сила
    pub all: Vec<[f32; 4]>,
    wait: f32,
    /// блики на своей машине: место и размер, цвет и сила
    pub glow: [[f32; 4]; 8],
    /// примятая трава
    pub press: Vec<[f32; 4]>,
}

/// Лампы на столбах и свет из окон.
fn lamps(world: Res<crate::Baked>, mut l: ResMut<Lamps>) {
    let about: serde_json::Value = std::fs::read(world.assets.join("world/world.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let n = |v: &serde_json::Value, k: &str, or: f64| v[k].as_f64().unwrap_or(or) as f32;
    l.all = about["lamps"].as_array().into_iter().flatten().filter(|a| a["on"].as_bool().unwrap_or(true)).map(|a| [n(a, "x", 0.0), n(a, "y", 0.0), n(a, "z", 0.0), n(a, "k", 1.0)]).collect();
}

/// Светят только шесть ближайших ламп, список пересматривается раз в 0,3 с.
fn nearest(time: Res<Time>, s: Res<Skies>, eye: Single<&Transform, With<Eye>>, mut l: ResMut<Lamps>, mut six: Local<[[f32; 4]; 6]>) {
    let l = &mut *l;
    l.wait -= time.delta_secs();
    if l.wait <= 0.0 {
        l.wait = 0.3;
        let at = eye.translation;
        let d = |a: &[f32; 4]| (a[0] - at.x).powi(2) + (a[2] - at.z).powi(2);
        l.all.sort_by(|a, b| d(a).total_cmp(&d(b)));
        *six = std::array::from_fn(|i| l.all.get(i).copied().unwrap_or_default());
    }
    let night = s.sky.env.night as f32;
    l.near = six.map(|a| [a[0], a[1], a[2], a[3] * night]);
}

#[derive(Component)]
struct Sun;

fn sun(mut commands: Commands) {
    commands.spawn((
        Sun,
        // цвет и сила солнца берутся из буфера; этот свет нужен только ради карт теней
        DirectionalLight { shadow_maps_enabled: true, ..default() },
        // как в игре: первая карта до 62 м, вторая до 230 м, последние 10 % первой переходят во вторую
        CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: 61.73, maximum_distance: 230.0, overlap_proportion: 0.0995, minimum_distance: 0.3 }.build(),
    ));
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut s: ResMut<Skies>, mut d: ResMut<Detail>) {
    if keys.just_pressed(KeyCode::KeyK) {
        d.thick = !d.thick;
    }
    if keys.just_pressed(KeyCode::KeyO) {
        // дальняя трава и размытая даль: один режим
        (d.grass, d.blur) = if d.blur > 0.0 { (120.0, 0.0) } else { (200.0, 0.5) };
    }
    if keys.just_pressed(KeyCode::KeyT) {
        s.skip += 1.0;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        let w = s.sky.env.weather.next();
        s.sky.env.weather = w;
        s.sky.env.auto = false;
    }
    if keys.just_pressed(KeyCode::KeyU) {
        s.adv = !s.adv;
    }
}

fn tick(time: Res<Time>, mode: Res<Mode>, mut s: ResMut<Skies>, mut air: ResMut<Air>, eye: Single<&Transform, With<Eye>>) {
    let s = &mut *s;
    let dt = if s.still { 0.0 } else { time.delta_secs_f64().min(0.05) };
    let _ = mode;
    let env = &mut s.sky.env;
    env.t += dt;
    let jump = s.skip.min(dt * 2.0);
    s.skip -= jump;
    env.time = (env.time + dt * 24.0 / (s.day * 60.0) + jump) % 24.0;
    let f = eye.forward();
    s.sky.update(dt, Look { x: eye.translation.x as f64, dir: [f.x as f64, f.y as f64, f.z as f64], menu: false });
    air.0.wet = s.sky.env.wet;
    air.0.snow = s.sky.env.snow_cover;
}

fn v(a: [f64; 3], w: f64) -> [f32; 4] {
    [a[0] as f32, a[1] as f32, a[2] as f32, w as f32]
}

#[allow(clippy::too_many_arguments)]
fn write(
    s: Res<Skies>,
    detail: Res<Detail>,
    lamps: Res<Lamps>,
    looks: Res<Looks>,
    player: Res<Player>,
    eye: Single<(&Transform, &Projection), With<Eye>>,
    mut sun: Single<&mut Transform, (With<Sun>, Without<Eye>)>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let (q, e, w) = (&s.sky.light, &s.sky.env, &s.sky.wonders);
    let (at, lens) = *eye;
    let c = at.translation.to_array().map(f64::from);
    let (fov, aspect, near) = match lens {
        Projection::Perspective(p) => (p.fov, p.aspect_ratio, p.near),
        _ => (1.0, 1.0, 0.3),
    };
    let tan = (fov * 0.5).tan();
    let one = |b: bool| if b { 1.0f64 } else { 0.0 };
    let dir = Vec3::new(q.sun_dir[0] as f32, q.sun_dir[1] as f32, q.sun_dir[2] as f32);
    **sun = Transform::from_translation(dir * 100.0).looking_to(-dir, if dir.y > 0.99 { Vec3::Z } else { Vec3::Y });

    // постобработка: формулы из post.js, раздел 3 главы о небе
    let (night, cloud) = (e.night, s.sky.cur.cloud);
    let exposure = 1.0 + 0.10 * night + 0.64 * (cloud - 0.5).max(0.0) * (1.0 - night) * (1.0 - e.snow_cover);
    let saturation = 1.05 - 0.10 * e.rain - 0.14 * night;
    let bloom = (0.055 + 0.13 * night + 0.03 * e.fog) * (1.0 - 0.6 * e.snow_cover * (1.0 - night));
    let ao = 0.8 * (1.0 - 0.65 * e.fog);
    let see = at.forward().dot(dir) as f64;
    let rays = if see > 0.15 && e.sun_el > -1.0 { (2.4 * (see - 0.15)).min(1.0) * (1.0 - 0.9 * cloud) * (0.25 + 0.5 * e.fog + 0.55 * (1.0 - e.sun_el / 22.0).max(0.0)) * 0.62 } else { 0.0 };
    let kmh = player.pose.v.len() * 3.6;

    let mut r: Vec<[f32; 4]> = Vec::with_capacity(ROWS);
    r.extend([
        v(c, e.t),
        v(q.sun_dir, q.haze_k),
        v(q.sun, q.fog_k),
        v(q.amb, q.fog_y),
        v(q.amb_g, q.fog_h),
        v(q.top, e.wet),
        v(q.hor, e.snow_cover),
        v(q.ss, e.rain),
        v(q.glow, night),
        q.wind.map(|x| x as f32),
        v(q.sway, 0.0),
        v([q.cloud_off[0], q.cloud_off[1], q.cloud_sh], e.flash),
        // листопад на дороге считается от леса вокруг, пока среднее
        v([one(s.adv), q.pud, 0.35], detail.grass as f64),
        v([MID as f64, CARD as f64, one(detail.thick)], q.cover),
    ]);
    r.extend(lamps.heads.iter().map(|h| h.0));
    r.extend(lamps.heads.iter().map(|h| h.1));
    r.extend(lamps.near);
    r.push(lamps.brake);
    r.extend((0..16).map(|i| lamps.press.get(i).copied().unwrap_or([1e6, 1e6, 0.0, 0.0])));
    r.push(v(q.moon, w.aurora));
    r.extend(w.ma.iter().map(|a| a.map(|x| x as f32)));
    r.extend(w.mb.iter().map(|a| a.map(|x| x as f32)));
    r.push(v(w.ja, q.sun_on));
    r.push(w.jb.map(|x| x as f32));
    r.push(v(e.mood.shade, e.mood.contrast));
    r.push(v(e.mood.light, exposure));
    r.push(v([saturation, bloom, ao], 0.0));
    r.push(v([e.bow, clamp01(rays), e.rain], kmh / 30.0));
    let k = detail.blur as f64;
    r.push([smooth(0.0, 0.35, k) as f32, smooth(0.12, 0.75, k) as f32, (detail.grass * 0.88).max(60.0), detail.blur]);
    r.push(at.right().extend(tan * aspect).to_array());
    r.push(at.up().extend(tan).to_array());
    r.push(at.back().extend(near).to_array());
    debug_assert_eq!(r.len(), ROWS);
    if let Some(mut b) = buffers.get_mut(&looks.world) {
        b.clear();
        b.extend(r);
    }
}

/// Фары и стоп-сигнал своей машины. `l`: место фары и стоп-сигнала в осях модели.
pub fn car_lights(slot: &mut ([f32; 4], [f32; 4]), p: V3, q: sputnik_core::vec::Quat, lamp: V3, lights: u8, night: f64) {
    let at = q.rot(lamp) + p;
    let far = lights == 2;
    let k = if lights > 0 { (0.55 + 0.45 * night) * if far { 1.25 } else { 1.0 } } else { 0.0 };
    slot.0 = [at.x as f32, at.y as f32, at.z as f32, k as f32];
    let d = q.rot(sputnik_core::vec::v3(1.0, if far { -0.012 } else { -0.028 }, 0.0).norm());
    slot.1 = [d.x as f32, d.y as f32, d.z as f32, if far { 1.0 } else { 0.0 }];
}
