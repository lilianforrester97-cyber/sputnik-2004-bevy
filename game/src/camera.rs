//! Камера: за машиной, подальше, с капота, у обочины и свободный полёт. Перенос `steady` и `moveCam` из main.js.
use crate::{
    Mode,
    drive::{Blend, Controls, Land, Player},
};
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    prelude::*,
};
use sputnik_core::{
    kit::{Rand, clamp, lerp, smooth},
    land::water_at,
    vec::{Quat as Q, V3, v3},
};
use std::f64::consts::{PI, TAU};

pub struct CameraPlugin;
impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rig>().add_systems(Update, (look, ride, fly, menu, photo).chain().in_set(Shoot).after(Blend));
    }
}

/// К концу этого набора камера на месте.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shoot;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Chase,
    Far,
    Hood,
    Side,
}

/// Камера игрока.
#[derive(Component)]
pub struct Eye;

/// Опора камеры: высота и уклон земли под машиной, сглаженные. Подвеска и мелкие кочки остаются машине.
struct Steady {
    y: f64,
    vy: f64,
    pitch: f64,
    roll: f64,
    b: V3,
    q: Q,
    ready: bool,
}

#[derive(Resource)]
pub struct Rig {
    pub view: View,
    yaw: f64,
    pitch: f64,
    /// Секунд с тех пор, как игрок крутил камеру.
    idle: f64,
    zoom: f64,
    cam_yaw: f64,
    rel: V3,
    lift: f64,
    side: Option<V3>,
    st: Steady,
    fov: f64,
    /// На следующем кадре камера прыгает на место, без плавности.
    pub snap: bool,
    /// Чувствительность мыши из настроек.
    pub sens: f64,
    /// Режим прошлого кадра.
    was: Mode,
    /// Угол обзора фоторежима.
    lens: f64,
    /// Секунд в меню.
    menu: f64,
    rand: Rand,
    /// Свободный полёт: место, скорость, взгляд.
    pub p: V3,
    v: V3,
    pub fly_yaw: f64,
    pub fly_pitch: f64,
    /// Скорость полёта, м/с.
    pub speed: f64,
    /// Редактор карты: мышь крутит камеру; клавиши заняты строкой поиска.
    pub turn: bool,
    pub deaf: bool,
}

/// Полёт и редактор карты делят одну камеру.
fn air(m: Mode) -> bool {
    matches!(m, Mode::Fly | Mode::Edit)
}

impl Rig {
    /// Поставить летающую камеру в точку: перелёт к месту, запуск сразу в редакторе.
    pub fn fly_to(&mut self, mode: Mode, p: V3, yaw: f64, pitch: f64) {
        (self.was, self.p, self.v, self.fly_yaw, self.fly_pitch) = (mode, p, V3::ZERO, yaw, pitch);
    }
}

impl Default for Rig {
    fn default() -> Self {
        let view = match crate::option("--view").as_deref() {
            Some("far") => View::Far,
            Some("hood") => View::Hood,
            Some("side") => View::Side,
            _ => View::Chase,
        };
        Rig { view, yaw: 0.0, pitch: 0.0, idle: 9.0, zoom: 1.0, cam_yaw: 0.0, rel: V3::ZERO, lift: 0.0, side: None, st: Steady { y: 0.0, vy: 0.0, pitch: 0.0, roll: 0.0, b: V3::ZERO, q: Q::ONE, ready: false }, fov: 58.0, snap: true, sens: 1.0, was: Mode::Menu, lens: 58.0, menu: 0.0, rand: Rand::new("camera"), p: V3::ZERO, v: V3::ZERO, fly_yaw: 0.0, fly_pitch: 0.0, speed: 26.0, turn: false, deaf: false }
    }
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
fn ease(k: f64, dt: f64) -> f64 {
    1.0 - (-k * dt).exp()
}

/// Мышь, правый стик, C, колесо; режим меняет ui, здесь камера переходит в новый.
fn look(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    wheel: Res<AccumulatedMouseScroll>,
    controls: Res<Controls>,
    mode: Res<Mode>,
    mut rig: ResMut<Rig>,
    eye: Single<&Transform, With<Eye>>,
) {
    let rig = &mut *rig;
    let d = motion.delta.as_dvec2();
    let drag = buttons.pressed(MouseButton::Left) || buttons.pressed(MouseButton::Right);
    if rig.was != *mode {
        if air(*mode) && air(rig.was) {
            // из полёта в редактор и обратно камера не сходит с места
        } else if matches!(*mode, Mode::Fly | Mode::Photo | Mode::Edit) {
            // полёт начинается от нынешней камеры
            let (yaw, pitch, _) = eye.rotation.to_euler(EulerRot::YXZ);
            let up = match *mode {
                Mode::Fly => 1.5,
                Mode::Edit => 5.0,
                _ => 0.0,
            };
            (rig.p, rig.v) = (v3(eye.translation.x as f64, eye.translation.y as f64 + up, eye.translation.z as f64), V3::ZERO);
            (rig.fly_yaw, rig.fly_pitch, rig.lens) = (yaw as f64, pitch as f64, rig.fov);
        } else if matches!(rig.was, Mode::Fly | Mode::Photo | Mode::Menu | Mode::Edit) {
            rig.snap = true;
        }
        rig.was = *mode;
    }
    match *mode {
        Mode::Drive => {
            if keys.just_pressed(KeyCode::KeyC) || pads.iter().any(|p| p.just_pressed(GamepadButton::North)) {
                rig.view = match rig.view {
                    View::Chase => View::Far,
                    View::Far => View::Hood,
                    View::Hood => View::Side,
                    View::Side => View::Chase,
                };
                (rig.yaw, rig.pitch, rig.snap) = (0.0, 0.0, true);
            }
            rig.idle = if drag && d.length_squared() > 0.0 {
                rig.yaw -= d.x * 0.0042 * rig.sens;
                rig.pitch = clamp(rig.pitch + d.y * 0.0042 * rig.sens, -0.25, 0.9);
                0.0
            } else {
                rig.idle
            };
            if controls.look != Vec2::ZERO {
                rig.yaw -= controls.look.x as f64 * 0.045;
                rig.pitch = clamp(rig.pitch + controls.look.y as f64 * 0.03, -0.25, 0.9);
                rig.idle = 0.0;
            }
            if wheel.delta.y != 0.0 {
                rig.zoom = clamp(rig.zoom * (1.0 - wheel.delta.y.signum() as f64 * 0.08), 0.6, 2.2);
            }
        }
        // в редакторе колесо делят скорость, кисть и панель: см. edit
        Mode::Edit if rig.turn => {
            rig.fly_yaw -= d.x * 0.0034;
            rig.fly_pitch = clamp(rig.fly_pitch - d.y * 0.0034, -1.55, 1.45);
        }
        Mode::Fly => {
            if drag {
                rig.fly_yaw -= d.x * 0.0034;
                rig.fly_pitch = clamp(rig.fly_pitch - d.y * 0.0034, -1.55, 1.45);
            }
            if wheel.delta.y != 0.0 {
                rig.speed = clamp(rig.speed * 1.18f64.powf(wheel.delta.y.signum() as f64), 2.0, 400.0);
            }
        }
        Mode::Photo => {
            if drag {
                rig.fly_yaw -= d.x * 0.0042 * rig.sens;
                rig.fly_pitch = clamp(rig.fly_pitch - d.y * 0.0042 * rig.sens, -1.45, 1.45);
            }
            if wheel.delta.y != 0.0 {
                rig.lens = clamp(rig.lens - wheel.delta.y.signum() as f64 * 3.0, 12.0, 95.0);
            }
        }
        Mode::Menu | Mode::Pause | Mode::Map | Mode::Edit => {}
    }
}

fn steady(st: &mut Steady, land: &Land, pl: &Player, snap: bool, dt: f64) {
    let (pose, pass) = (&pl.pose, &pl.car.pass);
    let f = pose.q.rot(V3::X);
    let h = f.x.hypot(f.z).max(1e-9);
    let (fx, fz) = (f.x / h, f.z / h);
    let (p, tall) = (pose.p, pass.h);
    let g = |a: f64, b: f64| land.map.drive(p.x + fx * a - fz * b, p.z + fz * a + fx * b).h;
    let (a, w) = ((pass.base / 2.0).max(1.2), (pass.width * 0.42).max(0.6));
    let (front, back, left, right) = (g(a, 0.0), g(-a, 0.0), g(0.0, -w), g(0.0, w));
    let mean = (front + back + left + right) / 4.0 + tall;
    let y = lerp(mean, p.y, smooth(0.2, 0.7, (p.y - mean).abs()));
    let (pitch, roll) = ((front - back).atan2(2.0 * a), (left - right).atan2(2.0 * w));
    if snap || !st.ready || (y - st.y).abs() > 3.0 {
        *st = Steady { y, vy: 0.0, pitch, roll, ready: true, ..*st };
    } else if dt > 0.0 {
        let n = (dt / 0.02).ceil();
        let d = dt / n;
        for _ in 0..n as usize {
            let e = y - st.y;
            st.vy += e * 20.0 * d;
            st.y += (st.vy + e * 8.0) * d;
        }
        let k = ease(3.0, dt);
        st.pitch += (pitch - st.pitch) * k;
        st.roll += (roll - st.roll) * k;
    }
    st.b = v3(p.x, st.y, p.z);
    let ((sp, cp), (sr, cr)) = (st.pitch.sin_cos(), st.roll.sin_cos());
    let f = v3(fx * cp, sp, fz * cp);
    let up = v3(-fz * cr, -sr, fx * cr).cross(f).norm();
    let q = Q::basis(f, up, f.cross(up));
    // десятая доля крена самой машины
    let c = pose.q;
    let k = if q.x * c.x + q.y * c.y + q.z * c.z + q.w * c.w < 0.0 { -1.0 } else { 1.0 };
    let m = |a: f64, b: f64| lerp(a, b * k, 0.1);
    st.q = if c.rot(V3::Y).y < 0.6 { c } else { Q { x: m(q.x, c.x), y: m(q.y, c.y), z: m(q.z, c.z), w: m(q.w, c.w) }.norm() };
}

fn aim(t: &mut Transform, at: V3, to: V3, up: V3) {
    *t = Transform::from_translation(at.f32().into()).looking_at(Vec3::from_array(to.f32()), Vec3::from_array(up.f32()));
}

fn ride(time: Res<Time>, mode: Res<Mode>, land: Res<Land>, buttons: Res<ButtonInput<MouseButton>>, mut pl: ResMut<Player>, mut rig: ResMut<Rig>, mut eye: Single<(&mut Transform, &mut Projection), With<Eye>>) {
    // на паузе камеру переключают и машину меняют: видно сразу
    if !matches!(*mode, Mode::Drive | Mode::Pause | Mode::Map) {
        return;
    }
    let rig = &mut *rig;
    let dt = time.delta_secs_f64();
    let snap = std::mem::take(&mut rig.snap) | std::mem::take(&mut pl.jumped);
    let pl = &*pl;
    let (pose, pass) = (&pl.pose, &*pl.car.pass);
    let sp = pose.v.len();
    rig.idle += dt;
    if rig.idle > 1.8 && sp > 3.0 && !buttons.any_pressed([MouseButton::Left, MouseButton::Right]) {
        let k = (-dt * 2.2).exp();
        rig.yaw *= k;
        rig.pitch *= k;
    }
    steady(&mut rig.st, &land, pl, snap, dt);
    let (p, f) = (pose.p, pose.q.rot(V3::X));
    let b = rig.st.b;
    let (t, lens) = &mut *eye;
    let mut direct = snap;
    let fov = match rig.view {
        View::Hood => {
            let at = rig.st.q.rot(v3(pass.eye[0] - pass.ox, pass.eye[1] - pass.h, -pass.oz)) + b;
            let dir = rig.st.q.rot(Q::axis(V3::Y, rig.yaw).rot(v3(1.0, -0.035, 0.0)));
            let up = rig.st.q.rot(V3::Y);
            aim(t, at, at + dir, (up + (V3::Y - up) * 0.4).norm());
            64.0 + sp * 0.06
        }
        View::Side => {
            if snap || rig.side.is_none_or(|s| p.dist(s) > 62.0) {
                let (r, s) = land.map.nearest(p.x, p.z);
                let a = land.map.at(r, s, 0.0);
                let d = if f.x * a.tx + f.z * a.tz >= 0.0 { 1.0 } else { -1.0 };
                let side = if rig.rand.chance(0.6) { -1.0 } else { 1.0 };
                let a = land.map.at(r, s + d * if snap { 14.0 } else { 38.0 }, side * (land.map.roads[r].kind.sh + 1.2));
                rig.side = Some(v3(a.x, a.y.max(land.map.ground(a.x, a.z)) + 1.1 + rig.rand.f(0.0, 1.6), a.z));
            }
            let at = rig.side.unwrap();
            aim(t, at, v3(p.x, rig.st.y + 0.35, p.z), V3::Y);
            direct = true;
            clamp(1500.0 / p.dist(at).max(18.0), 22.0, 60.0)
        }
        view => {
            let far = view == View::Far;
            let long = (pass.length / 4.72).max(0.86).powf(0.8) + if pl.car.tow.is_some() { 0.6 } else { 0.0 };
            let tall = (pass.height / 1.42).max(0.9).powf(0.75);
            let (d, h) = (if far { 9.6 } else { 6.1 } * rig.zoom * long, if far { 3.0 } else { 1.95 } * tall);
            let mut yaw = f.x.atan2(f.z);
            if sp > 4.0 && pl.car.gear != 0 {
                yaw += clamp(wrap(pose.v.x.atan2(pose.v.z) - yaw), -0.9, 0.9) * 0.55;
            }
            rig.cam_yaw += wrap(yaw - rig.cam_yaw) * if snap { 1.0 } else { ease(4.6, dt) };
            let (y, cy) = (rig.cam_yaw + rig.yaw, rig.pitch.cos());
            let floor = rig.st.y - pass.h;
            let rel = v3(p.x - y.sin() * d * cy, floor + h + rig.pitch.sin() * d, p.z - y.cos() * d * cy) - b;
            rig.rel = v3(rel.x, if snap { rel.y } else { rig.rel.y + (rel.y - rig.rel.y) * ease(7.0, dt) }, rel.z);
            let mut at = b + rig.rel;
            // не под землёй и не в воде
            let g = land.map.drive(at.x, at.z).h.max(water_at(at.x, at.z)) + 0.8;
            let need = (g - at.y).max(0.0);
            rig.lift = if snap { need } else { rig.lift + (need - rig.lift) * ease(if need > rig.lift { 6.0 } else { 2.0 }, dt) };
            at.y = (at.y + rig.lift).max(g - 0.45);
            aim(t, at, v3(p.x + y.sin() * 5.0, floor + 1.12 * tall + if far { 0.1 } else { 0.0 }, p.z + y.cos() * 5.0), V3::Y);
            56.0 + smooth(8.0, 42.0, sp) * 7.0
        }
    };
    rig.fov += (fov - rig.fov) * if direct { 1.0 } else { (dt * 1.3).min(1.0) };
    zoom(lens, rig.fov);
}

fn zoom(lens: &mut Projection, deg: f64) {
    if let Projection::Perspective(p) = lens {
        p.fov = deg.to_radians() as f32;
    }
}

fn fly(time: Res<Time>, mode: Res<Mode>, land: Res<Land>, keys: Res<ButtonInput<KeyCode>>, mut rig: ResMut<Rig>, mut eye: Single<(&mut Transform, &mut Projection), With<Eye>>) {
    if !air(*mode) {
        return;
    }
    let rig = &mut *rig;
    let dt = time.delta_secs_f64();
    let q = Q::axis(V3::Y, rig.fly_yaw).times(Q::axis(V3::X, rig.fly_pitch));
    // Ctrl+S сохраняет карту, а не ведёт камеру назад
    let deaf = *mode == Mode::Edit && (rig.deaf || keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]));
    let on = |a: KeyCode, b: KeyCode| f64::from(u8::from(!deaf && (keys.pressed(a) || keys.pressed(b))));
    let ahead = on(KeyCode::KeyW, KeyCode::ArrowUp) - on(KeyCode::KeyS, KeyCode::ArrowDown);
    let right = on(KeyCode::KeyD, KeyCode::ArrowRight) - on(KeyCode::KeyA, KeyCode::ArrowLeft);
    let up = on(KeyCode::KeyE, KeyCode::KeyE) - on(KeyCode::KeyQ, KeyCode::KeyQ);
    let want = (q.rot(-V3::Z) * ahead + q.rot(V3::X) * right + V3::Y * up) * (rig.speed * if keys.pressed(KeyCode::ShiftLeft) { 4.0 } else { 1.0 });
    rig.v += (want - rig.v) * ease(9.0, dt);
    rig.p += rig.v * dt;
    rig.p.x = clamp(rig.p.x, -2700.0, 2700.0);
    rig.p.z = clamp(rig.p.z, -2000.0, 2000.0);
    rig.p.y = clamp(rig.p.y, land.map.ground(rig.p.x, rig.p.z).max(water_at(rig.p.x, rig.p.z)) + 0.6, 1500.0);
    let (t, lens) = &mut *eye;
    **t = Transform { translation: rig.p.f32().into(), rotation: Quat::from_array(q.f32()), scale: Vec3::ONE };
    rig.fov = 58.0;
    zoom(lens, 58.0);
}

/// Главное меню: камера медленно летит вдоль тракта.
fn menu(time: Res<Time>, mode: Res<Mode>, land: Res<Land>, mut rig: ResMut<Rig>, mut eye: Single<(&mut Transform, &mut Projection), With<Eye>>) {
    if *mode != Mode::Menu {
        return;
    }
    rig.menu += time.delta_secs_f64();
    let (t, lens) = &mut *eye;
    let s = 1010.0 + rig.menu * 2.2;
    let a = land.map.at(0, s, 9.0 + (rig.menu * 0.05).sin() * 3.0);
    let b = land.map.at(0, s + 70.0, 34.0);
    aim(t, v3(a.x, a.y + 7.5 + (rig.menu * 0.07).sin() * 1.6, a.z), v3(b.x, b.y - 1.0, b.z), V3::Y);
    rig.fov = 52.0;
    zoom(lens, 52.0);
}

/// Фоторежим: полёт без разгона, не дальше 400 м от машины.
fn photo(time: Res<Time>, mode: Res<Mode>, land: Res<Land>, pl: Res<Player>, keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, controls: Res<Controls>, mut rig: ResMut<Rig>, mut eye: Single<(&mut Transform, &mut Projection), With<Eye>>) {
    if *mode != Mode::Photo {
        return;
    }
    let rig = &mut *rig;
    let dt = time.delta_secs_f64();
    rig.fly_yaw -= controls.look.x as f64 * 0.045;
    rig.fly_pitch = clamp(rig.fly_pitch - controls.look.y as f64 * 0.03, -1.45, 1.45);
    let q = Q::axis(V3::Y, rig.fly_yaw).times(Q::axis(V3::X, rig.fly_pitch));
    let on = |a: KeyCode, b: KeyCode| f64::from(u8::from(keys.pressed(a) || keys.pressed(b)));
    let stick = pads.iter().next().map_or(Vec2::ZERO, |p| p.left_stick());
    let dead = |v: f32| if v.abs() < 0.12 { 0.0 } else { v as f64 };
    let ahead = on(KeyCode::KeyW, KeyCode::ArrowUp) - on(KeyCode::KeyS, KeyCode::ArrowDown) + dead(stick.y);
    let right = on(KeyCode::KeyD, KeyCode::ArrowRight) - on(KeyCode::KeyA, KeyCode::ArrowLeft) + dead(stick.x);
    let up = on(KeyCode::KeyE, KeyCode::KeyE) - on(KeyCode::KeyQ, KeyCode::KeyQ);
    rig.p += (q.rot(-V3::Z) * ahead + q.rot(V3::X) * right + V3::Y * up) * (if keys.pressed(KeyCode::ShiftLeft) { 22.0 } else { 7.0 } * dt);
    let car = pl.pose.p;
    let far = rig.p.dist(car);
    if far > 400.0 {
        rig.p = car + (rig.p - car) * (400.0 / far);
    }
    rig.p.y = rig.p.y.max(land.map.drive(rig.p.x, rig.p.z).h + 0.25).max(water_at(rig.p.x, rig.p.z) + 0.3);
    let (t, lens) = &mut *eye;
    **t = Transform { translation: rig.p.f32().into(), rotation: Quat::from_array(q.f32()), scale: Vec3::ONE };
    rig.fov = rig.lens;
    zoom(lens, rig.lens);
}
