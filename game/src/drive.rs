//! Езда: ввод, шаг физики 120 раз в секунду, плавная картинка между шагами, возврат на дорогу.
use crate::{Baked, Mode, option};
use bevy::{input::gamepad::Gamepad, prelude::*};
use sputnik_core::{
    fleet::Ride,
    kit::{clamp, lerp},
    land::water_at,
    map::{Drive, Map, SIZE},
    vec::{Quat as Q, V3},
    vehicle::{Car, Colliders, Input, Passport, Weather},
};
use std::{borrow::Cow, collections::HashMap, sync::Arc};

pub struct DrivePlugin;
impl Plugin for DrivePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(120.0))
            .init_resource::<Controls>()
            .init_resource::<Air>()
            .add_systems(PreUpdate, read_input.after(bevy::input::InputSystems))
            // порядок игры: своя машина, трафик с ударами по ней, спасение, подсказки
            .add_systems(FixedUpdate, (step.run_if(in_mode(Mode::Drive)), crate::fleet::tick, home, crate::fleet::hint).chain())
            .add_systems(Update, (keys, blend.run_if(in_mode(Mode::Drive))).chain().in_set(Blend));
    }
}

/// К концу этого набора готово плавное положение машины.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Blend;

pub fn in_mode(m: Mode) -> impl Fn(Res<Mode>) -> bool + Clone {
    move |now: Res<Mode>| *now == m
}

/// Карта, препятствия и паспорта: всё, на чём стоит физика.
#[derive(Resource)]
pub struct Land {
    /// Общая: посадка травы читает её из других потоков.
    pub map: Arc<Map>,
    pub col: Colliders,
    pub cars: HashMap<String, Arc<Passport>>,
}

/// Погода для шин.
#[derive(Resource, Default)]
pub struct Air(pub Weather);

#[derive(Resource, Default)]
pub struct Controls {
    pub input: Input,
    /// Отклонение правого стика за кадр.
    pub look: Vec2,
}

/// Положение машины для рисования.
#[derive(Clone, Debug)]
pub struct Pose {
    pub p: V3,
    pub q: Q,
    pub v: V3,
    /// (ход подвески, угол качения)
    pub wheels: Vec<(f64, f64)>,
    pub steer: f64,
    pub lean: f64,
}

impl Pose {
    pub fn of(c: &Car) -> Pose {
        Pose { p: c.p, q: c.q, v: c.v, wheels: c.wheels.iter().map(|w| (w.comp - c.pass.droop, w.spin)).collect(), steer: c.steer, lean: c.lean }
    }
    pub fn mix(&self, b: &Pose, t: f64) -> Pose {
        Pose {
            p: self.p + (b.p - self.p) * t,
            q: turn(self.q, b.q, t),
            v: self.v + (b.v - self.v) * t,
            wheels: self.wheels.iter().zip(&b.wheels).map(|(a, b)| (lerp(a.0, b.0, t), lerp(a.1, b.1, t))).collect(),
            steer: lerp(self.steer, b.steer, t),
            lean: lerp(self.lean, b.lean, t),
        }
    }
    /// Точка на земле под центром масс.
    pub fn ground(&self, pass: &Passport) -> V3 {
        self.p - self.q.rot(V3::Y) * pass.h
    }
}

/// Поворот между a и b.
pub fn turn(a: Q, b: Q, t: f64) -> Q {
    let k = if a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w < 0.0 { -1.0 } else { 1.0 };
    let q = |a: f64, b: f64| lerp(a, b * k, t);
    Q { x: q(a.x, b.x), y: q(a.y, b.y), z: q(a.z, b.z), w: q(a.w, b.w) }.norm()
}

#[derive(Resource)]
pub struct Player {
    pub car: Car,
    pub id: String,
    /// Цвет, комплектация и грязь: остаются на машине, когда из неё пересели.
    pub ride: Ride,
    was: Pose,
    now: Pose,
    /// Плавное положение для этого кадра.
    pub pose: Pose,
    /// Машину переставили: камера прыгает к ней.
    pub jumped: bool,
    water: f64,
    flip: f64,
    pub hint: Cow<'static, str>,
}

impl Player {
    pub fn new(land: &Land, id: &str) -> Player {
        let mut car = Car::new(land.cars[id].clone());
        car.place(&land.map, 0, 40.0, 1.78, 1.0);
        let pose = Pose::of(&car);
        Player { car, id: id.into(), ride: Ride { id: id.into(), ..default() }, was: pose.clone(), now: pose.clone(), pose, jumped: true, water: 0.0, flip: 0.0, hint: "".into() }
    }
    /// После перестановки: без размазывания между старым и новым местом.
    pub fn snap(&mut self) {
        self.now = Pose::of(&self.car);
        self.was = self.now.clone();
        self.pose = self.now.clone();
        self.jumped = true;
        self.hint = "".into();
        self.water = 0.0;
        self.flip = 0.0;
    }
    /// Вернуть на ближайшую дорогу, в ту же сторону.
    pub fn to_road(&mut self, map: &Map) {
        let (r, s) = map.nearest(self.car.p.x, self.car.p.z);
        let road = &map.roads[r];
        let a = map.at(r, s, 0.0);
        let d = if self.car.f.x * a.tx + self.car.f.z * a.tz >= 0.0 { 1.0 } else { -1.0 };
        let s = if road.closed { s } else { clamp(s, 8.0, road.len - 8.0) };
        self.car.place(map, r, s, road.kind.lane * d, d);
        self.snap();
    }
}

/// Проверочный запуск: `--place дорога:метры` ставит машину, `--drive 6` проезжает столько секунд сама.
pub fn setup(world: &Baked) -> std::io::Result<(Land, Player)> {
    let land = Land { map: Arc::new(Map::load(&world.assets)?), col: Colliders::load(&world.assets)?, cars: Passport::load_all(&world.assets)? };
    let mut player = Player::new(&land, "bmw-e34-touring");
    if let Some((road, s)) = option("--place").and_then(|v| Some((land.map.road_id(v.split(':').next()?)?, v.split(':').nth(1)?.parse::<f64>().ok()?))) {
        player.car.place(&land.map, road, s, land.map.roads[road].kind.lane, 1.0);
    }
    let seconds: f64 = option("--drive").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    for _ in 0..(seconds * 120.0) as usize {
        let i = autopilot(&land.map, &player.car, 22.0);
        player.car.update(1.0 / 120.0, i, Weather::default(), &*land.map, &land.col);
    }
    player.snap();
    Ok((land, player))
}

/// Едет по своей полосе: для проверок.
fn autopilot(map: &Map, car: &Car, speed: f64) -> Input {
    let (road, s) = match map.road(car.p.x, car.p.z, None, None) {
        Some(q) => (q.road, q.s),
        None => map.nearest(car.p.x, car.p.z),
    };
    let sp = car.speed();
    let a = map.at(road, s + 6.0 + sp * 0.6, map.roads[road].kind.lane);
    let (dx, dz) = (a.x - car.p.x, a.z - car.p.z);
    let turn = (dx * car.r.x + dz * car.r.z).atan2(dx * car.f.x + dz * car.f.z);
    Input { throttle: if sp < speed { 0.8 } else { 0.0 }, brake: if sp > speed + 2.0 { 0.4 } else { 0.0 }, steer: clamp(turn * 1.8, -1.0, 1.0), hand: false }
}

fn read_input(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mut c: ResMut<Controls>) {
    let on = |a: KeyCode, b: KeyCode| f64::from(u8::from(keys.pressed(a) || keys.pressed(b)));
    let mut i = Input { throttle: on(KeyCode::KeyW, KeyCode::ArrowUp), brake: on(KeyCode::KeyS, KeyCode::ArrowDown), steer: on(KeyCode::KeyD, KeyCode::ArrowRight) - on(KeyCode::KeyA, KeyCode::ArrowLeft), hand: keys.pressed(KeyCode::Space) };
    c.look = Vec2::ZERO;
    let dead = |x: f32| if x.abs() < 0.12 { 0.0 } else { (x - x.signum() * 0.12) / 0.88 };
    if let Some(p) = pads.iter().next() {
        let axis = |a| dead(p.get(a).unwrap_or(0.0));
        let x = axis(GamepadAxis::LeftStickX) as f64;
        i.steer = clamp(i.steer + x.signum() * x.abs().powf(1.5), -1.0, 1.0);
        i.throttle = i.throttle.max(p.get(GamepadButton::RightTrigger2).unwrap_or(0.0) as f64);
        i.brake = i.brake.max(p.get(GamepadButton::LeftTrigger2).unwrap_or(0.0) as f64);
        i.hand |= p.pressed(GamepadButton::South);
        c.look = Vec2::new(axis(GamepadAxis::RightStickX), -axis(GamepadAxis::RightStickY));
    }
    c.input = i;
}

fn step(land: Res<Land>, air: Res<Air>, c: Res<Controls>, time: Res<Time>, mut pl: ResMut<Player>) {
    pl.car.update(time.delta_secs_f64(), c.input, air.0, &*land.map, &land.col);
}

/// После ударов о трафик место машины окончательное. Заблудившаяся возвращается на дорогу.
fn home(land: Res<Land>, c: Res<Controls>, mode: Res<Mode>, time: Res<Time>, mut pl: ResMut<Player>) {
    let pl = &mut *pl;
    let dt = time.delta_secs_f64();
    pl.was = std::mem::replace(&mut pl.now, Pose::of(&pl.car));
    if *mode != Mode::Drive {
        pl.hint = "".into();
        return;
    }
    let car = &pl.car;
    let (o, sp): (Drive, f64) = (land.map.drive(car.p.x, car.p.z), car.speed());
    let deep = water_at(car.p.x, car.p.z) - (car.p.y - car.pass.h);
    pl.water = if deep > 0.75 { pl.water + dt } else { 0.0 };
    pl.flip = if car.u.y < 0.35 && sp < 2.0 { pl.flip + dt } else { 0.0 };
    let lost = pl.water > 1.4 || car.p.x.abs() > SIZE[0] - 40.0 || car.p.z.abs() > SIZE[1] - 40.0 || car.p.y < o.h - 4.0 || !(car.p.x + car.v.x).is_finite();
    pl.hint = if pl.flip > 1.5 || (o.d.abs() > 14.0 && sp < 1.2 && (c.input.throttle > 0.5 || pl.water > 0.0)) { "Нажмите R, чтобы вернуться на дорогу" } else { "" }.into();
    if lost {
        if !car.p.x.is_finite() {
            pl.car.stand(0.0, 0.0, 0.0, 0.0);
        }
        pl.to_road(&land.map);
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mode: Res<Mode>, land: Res<Land>, mut pl: ResMut<Player>) {
    if *mode != Mode::Drive {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) || pads.iter().any(|p| p.just_pressed(GamepadButton::East)) {
        pl.to_road(&land.map);
    }
}

fn blend(time: Res<Time<Fixed>>, mut pl: ResMut<Player>) {
    let t = time.overstep_fraction_f64();
    pl.pose = pl.was.mix(&pl.now, t);
}
