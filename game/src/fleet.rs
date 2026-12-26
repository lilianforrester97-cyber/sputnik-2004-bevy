//! Трафик, стоящие машины и прицепы на экране, пересадка по Enter и сцепка по B. Сама логика в sputnik_core::fleet.
use crate::{
    Baked, Mode,
    camera::{Eye, Shoot},
    car::{self, Garage, Lights, Machine, Panel, Stance},
    drive::{Blend, Land, Player, Pose, turn},
    light::{Lamps, Skies, Written},
    option,
};
use bevy::prelude::*;
use sputnik_core::{
    fauna::Herds,
    fleet::{Fleet, Ride, Stands, TRAILER, Trailer},
    fleet_traffic::Traffic,
    kit::{Rand, clamp, lerp},
    map::Map,
    vec::{Quat as Q, V3},
    vehicle::{Car, Passport},
};
use std::{borrow::Cow, collections::HashMap};

/// Машин в трафике на качестве «высокое».
const WANT: usize = 10;
/// До скольких метров видны стоящие и движущиеся машины.
const STILL: f32 = 420.0;
const MOVING: f32 = 630.0;

pub struct FleetPlugin;
impl Plugin for FleetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, settle).add_systems(Update, acts.before(Blend)).add_systems(Update, show.after(Shoot).after(car::shine).before(car::send).before(Written));
    }
}

/// Все чужие машины: логика, положения двух последних шагов и картинки.
#[derive(Resource)]
pub struct Convoy {
    pub fleet: Fleet,
    /// Машина и прицеп рядом с игроком.
    near: Option<usize>,
    reach: Option<usize>,
    /// Ближайшая к камере машина трафика: светит фарами.
    held: Option<(usize, u32)>,
    traffic: Vec<Track<Mark>>,
    trailers: Vec<Track<Pose>>,
    shown: Shown,
    /// Что случилось: видно в подсказке пару секунд.
    note: Cow<'static, str>,
    note_for: f64,
}

/// То, что делают меню и гараж.
impl Convoy {
    /// Сесть в машину `pass` на том же месте. Прицеп переходит к ней, если она может его везти, иначе остаётся стоять.
    pub fn change(&mut self, pl: &mut Player, pass: std::sync::Arc<Passport>) -> bool {
        let (x, y, z, yaw) = (pl.car.p.x, pl.car.p.y - pl.car.pass.h, pl.car.p.z, (-pl.car.f.z).atan2(pl.car.f.x));
        let behind = self.fleet.unhitch(&mut pl.car);
        pl.id = pass.id.clone();
        pl.ride = Ride { id: pass.id.clone(), ..default() };
        pl.car.setup(pass);
        pl.car.stand(x, y + 0.05, z, yaw);
        let pulls = pl.car.pass.hitch.is_some();
        if let Some(i) = behind.filter(|_| pulls) {
            self.fleet.hitch(&mut pl.car, i);
            pl.car.pull();
        }
        pl.snap();
        behind.is_none() || pulls
    }
    /// Прицеп из гаража: -1 никакого, 0 пустой, 1 полог, 2 тент, 3 дрова. Ложь: машина прицеп не возит.
    pub fn give(&mut self, pl: &mut Player, map: &Map, kind: i32) -> bool {
        if kind >= 0 && pl.car.pass.hitch.is_none() {
            return false;
        }
        self.fleet.drop_towed(&mut pl.car);
        if kind >= 0 && let Some(i) = self.fleet.add_trailer(map, pl.car.p.x, pl.car.p.z, 0.0, kind as usize) {
            self.fleet.hitch(&mut pl.car, i);
            pl.car.pull();
        }
        true
    }
    /// Какой прицеп за машиной: -1, если никакого.
    pub fn towed(&self) -> i32 {
        self.fleet.towed().map_or(-1, |t| t.opt as i32)
    }
    /// Редактор карты: машина встаёт, переезжает или исчезает (`to` пусто). Возвращает её ключ.
    pub fn arrange(&mut self, land: &mut Land, key: Option<u32>, (id, paint, opt): (&str, Option<u32>, Option<usize>), to: Option<[f64; 3]>) -> Option<u32> {
        // номера рядом стоящих сдвинутся
        (self.near, self.reach) = (None, None);
        let i = key.and_then(|k| self.fleet.parked.iter().position(|o| o.key == k));
        match (i, to) {
            (Some(i), Some([x, z, yaw])) => {
                self.fleet.shift(&land.map, &mut land.col, i, x, z, yaw);
                self.shown.moved.extend(key);
                key
            }
            (None, Some([x, z, yaw])) => {
                self.shown.stale = true;
                self.fleet.park(&land.map, &mut land.col, id, x, z, yaw, paint, opt).map(|o| o.key)
            }
            (Some(i), None) => {
                self.shown.stale = true;
                self.fleet.lift(&mut land.col, i);
                None
            }
            (None, None) => None,
        }
    }
    /// Мойка моет и прицеп.
    pub fn wash(&mut self, pl: &mut Player, dust: bool, mud: bool) {
        let clean = |d: &mut [f64; 2]| *d = [if dust { 0.0 } else { d[0] }, if mud { 0.0 } else { d[1] }];
        clean(&mut pl.ride.dirt);
        self.fleet.trailers.iter_mut().filter(|t| t.body.is_none()).for_each(|t| clean(&mut t.dirt));
    }
}

/// Два последних шага.
struct Track<T> {
    was: T,
    now: T,
}
impl<T: Clone> Track<T> {
    fn new(v: T) -> Self {
        Track { was: v.clone(), now: v }
    }
    /// jump: переставили, размазывать нельзя.
    fn push(&mut self, v: T, jump: bool) {
        self.was = if jump { v.clone() } else { std::mem::replace(&mut self.now, v.clone()) };
        self.now = v;
    }
}

/// Машина трафика в одном шаге: только то, что меняется плавно.
#[derive(Clone)]
struct Mark {
    key: u32,
    p: V3,
    q: Q,
    way: f64,
    steer: f64,
    lean: f64,
    roll: f64,
    pitch: f64,
    tail: Option<(V3, Q)>,
}
impl Mark {
    fn of(t: &Traffic) -> Mark {
        Mark { key: t.key, p: t.p, q: t.q, way: t.way, steer: t.steer, lean: t.lean, roll: t.roll, pitch: t.pitch, tail: t.tail.as_ref().map(|q| (q.p, q.q)) }
    }
    fn mix(&self, b: &Mark, t: f64) -> Mark {
        let l = |a: f64, b: f64| lerp(a, b, t);
        let place = |a: (V3, Q), b: (V3, Q)| (a.0 + (b.0 - a.0) * t, turn(a.1, b.1, t));
        let (p, q) = place((self.p, self.q), (b.p, b.q));
        Mark { key: b.key, p, q, way: l(self.way, b.way), steer: l(self.steer, b.steer), lean: l(self.lean, b.lean), roll: l(self.roll, b.roll), pitch: l(self.pitch, b.pitch), tail: b.tail.map(|c| self.tail.map_or(c, |a| place(a, c))) }
    }
}

/// Что сейчас стоит на экране.
#[derive(Default)]
struct Shown {
    /// (какая это машина, она сама, её прицеп)
    traffic: Vec<Option<(u32, Machine, Option<Machine>)>>,
    trailers: Vec<Option<(u32, Machine)>>,
    /// Стоящие: номер в буфере и сущность.
    parked: HashMap<u32, (u32, Entity)>,
    /// Список стоящих изменился.
    stale: bool,
    /// Кого переставил редактор карты.
    moved: Vec<u32>,
}

/// Звери рождаются до машин, потом встают машины и прицепы.
fn settle(mut commands: Commands, world: Res<Baked>, mut land: ResMut<Land>) {
    let start = std::time::Instant::now();
    let land = &mut *land;
    let herds = Herds::read(&world.about).expect("нет стад в world.json");
    commands.insert_resource(crate::fauna::Wild::new(herds, land));
    // для сверочных кадров трафик всегда один и тот же
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dice = Rand::new(if option("--shot").is_some() { "shot".into() } else { format!("трафик {clock}") });
    let mut fleet = Fleet::new(land.cars.clone(), WANT, dice);
    fleet.settle(&land.map, &mut land.col, &Stands::read(&world.about).expect("нет машин в world.json"), &world.layout);
    for l in &fleet.log {
        warn!("стоянка: {l}");
    }
    info!("стоят машин {}, прицепов {}, за {:.2} с", fleet.parked.len(), fleet.trailers.len(), start.elapsed().as_secs_f32());
    commands.insert_resource(Convoy { fleet, near: None, reach: None, held: None, traffic: Vec::new(), trailers: Vec::new(), shown: Shown { stale: true, ..default() }, note: "".into(), note_for: 0.0 });
}

fn lives(mode: Mode) -> bool {
    matches!(mode, Mode::Menu | Mode::Drive | Mode::Fly)
}

/// Прицеп стоит сам или едет за игроком.
fn body<'a>(t: &'a Trailer, car: &'a Car) -> Option<&'a Car> {
    t.body.as_deref().or(car.tow.as_deref())
}

/// Шаг трафика сразу после шага своей машины: удары идут в обе стороны.
pub fn tick(mode: Res<Mode>, time: Res<Time>, land: Res<Land>, skies: Res<Skies>, mut pl: ResMut<Player>, mut c: ResMut<Convoy>) {
    let (c, car) = (&mut *c, &mut pl.car);
    if !lives(*mode) {
        // всё замерло: и плавность между шагами тоже
        c.traffic.iter_mut().for_each(|t| t.was = t.now.clone());
        c.trailers.iter_mut().for_each(|t| t.was = t.now.clone());
        return;
    }
    let (dt, drive) = (time.delta_secs_f64(), *mode == Mode::Drive);
    if !drive {
        car.hit = 0.0;
    }
    c.fleet.update(dt, &skies.sky.env, car, &land.map, &land.col, drive);
    let slow = drive && car.speed() < 2.5;
    c.near = if slow { c.fleet.beside(car) } else { None };
    c.reach = if slow { c.fleet.reach(car) } else { None };
    c.note_for -= dt;

    for (i, t) in c.fleet.traffic.iter().enumerate() {
        let m = Mark::of(t);
        match c.traffic.get_mut(i) {
            Some(q) => {
                let jump = q.now.key != m.key || q.now.p.dist(m.p) > 3.0;
                q.push(m, jump);
            }
            None => c.traffic.push(Track::new(m)),
        }
    }
    for (i, b) in c.fleet.trailers.iter().filter_map(|t| body(t, car)).enumerate() {
        let p = Pose::of(b);
        match c.trailers.get_mut(i) {
            Some(q) => {
                let jump = q.now.p.dist(p.p) > 3.0;
                q.push(p, jump);
            }
            None => c.trailers.push(Track::new(p)),
        }
    }
}

/// Подсказка, если нет более важной.
pub fn hint(c: Res<Convoy>, mut pl: ResMut<Player>) {
    if !pl.hint.is_empty() {
        return;
    }
    let new: Cow<'static, str> = if c.note_for > 0.0 {
        c.note.clone()
    } else if c.reach.is_some() {
        "B: прицепить прицеп".into()
    } else if let Some(o) = c.near.and_then(|i| c.fleet.parked.get(i)) {
        format!("Enter: пересесть, {}", o.pass.name).into()
    } else {
        return;
    };
    pl.hint = new;
}

/// Enter: пересесть в машину рядом. B: прицепить и отцепить.
fn acts(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mode: Res<Mode>, mut land: ResMut<Land>, mut c: ResMut<Convoy>, mut pl: ResMut<Player>) {
    let swap = keys.just_pressed(KeyCode::Enter) || pads.iter().any(|p| p.just_pressed(GamepadButton::LeftThumb));
    let hitch = keys.just_pressed(KeyCode::KeyB);
    if *mode != Mode::Drive || !(swap || hitch) {
        return;
    }
    let (land, c, pl) = (&mut *land, &mut *c, &mut *pl);
    let speed = pl.car.speed();
    let mut say = |s: Cow<'static, str>| (c.note, c.note_for) = (s, 2.5);
    if swap && speed <= 2.5 && let Some(i) = c.near.take() {
        c.fleet.swap(&land.map, &mut land.col, &mut pl.car, &mut pl.ride, i);
        c.shown.stale = true;
        c.reach = None;
        pl.id = pl.ride.id.clone();
        say(pl.car.pass.name.clone().into());
        pl.snap();
        return;
    }
    if !hitch {
        return;
    }
    if pl.car.tow.is_some() {
        if speed > 1.0 {
            say("Сначала остановитесь".into());
        } else {
            c.fleet.unhitch(&mut pl.car);
            say("Прицеп отцеплен".into());
        }
    } else if let Some(i) = c.reach {
        if speed <= 1.5 {
            c.fleet.hitch(&mut pl.car, i);
            c.reach = None;
            say("Прицеп прицеплен".into());
        }
    } else if pl.car.pass.hitch.is_some() {
        say("Подъедьте задом к дышлу прицепа".into());
    } else {
        say("Эта машина прицеп не возит".into());
    }
}

fn dirty(d: [f64; 2]) -> [f32; 4] {
    [d[0] as f32, d[1] as f32, 0.0, 0.0]
}
fn at(p: V3, q: Q) -> Transform {
    Transform { translation: p.f32().into(), rotation: Quat::from_array(q.f32()), scale: Vec3::ONE }
}
/// Угол колеса по пройденному пути.
fn rolled(pass: &Passport, way: f64) -> impl Fn(&str) -> Option<(f64, f64)> {
    move |name| Some((0.0, way / pass.wheel_radius(Some(name))))
}

/// Картинки идут за логикой: новые машины собираются, пропавшие разбираются.
#[allow(clippy::too_many_arguments)]
pub fn show(
    mut commands: Commands,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    skies: Res<Skies>,
    panel: Res<Panel>,
    player: Res<Player>,
    mut c: ResMut<Convoy>,
    mut garage: ResMut<Garage>,
    mut lamps: ResMut<Lamps>,
    mut passing: ResMut<crate::audio::Passing>,
    eye: Single<&Transform, With<Eye>>,
    mut places: Query<&mut Transform, Without<Eye>>,
) {
    let (c, garage, e) = (&mut *c, &mut *garage, &skies.sky.env);
    let (mix, dt) = (fixed.overstep_fraction_f64(), time.delta_secs());
    let camera = V3 { x: eye.translation.x as f64, y: eye.translation.y as f64, z: eye.translation.z as f64 };
    let on = u8::from(e.night > 0.15 || e.rain > 0.2 || e.fog > 0.4 || e.snow > 0.2 || e.sun_el < 4.0);
    let wipers = u8::from(e.rain > 0.2 || e.snow > 0.3);
    let blink = e.t % 0.8 < 0.42;
    let near = c.fleet.near(camera, &mut c.held);
    if near.is_none() {
        lamps.heads[1].0[3] = 0.0;
    }
    passing.0 = None;

    /* трафик */
    c.shown.traffic.resize_with(c.fleet.traffic.len(), || None);
    for (i, ((t, track), shown)) in c.fleet.traffic.iter().zip(&c.traffic).zip(&mut c.shown.traffic).enumerate() {
        let m = track.was.mix(&track.now, mix);
        if shown.as_ref().is_some_and(|(key, ..)| !t.live || *key != t.key) {
            let (_, car, tail) = shown.take().unwrap();
            car.free(&mut commands, garage);
            if let Some(q) = tail {
                q.free(&mut commands, garage);
            }
        }
        if !t.live {
            continue;
        }
        if shown.is_none() {
            let Some(car) = garage.machine(&mut commands, &t.pass.id, t.opt, t.paint, Some(MOVING), at(m.p, m.q)) else { continue };
            let mut tail = t.tail.as_ref().zip(m.tail).and_then(|(q, (p, turn))| garage.machine(&mut commands, TRAILER, Some(q.opt), None, Some(MOVING), at(p, turn)));
            if let Some(q) = &mut tail {
                q.leg(false, &mut commands);
            }
            *shown = Some((t.key, car, tail));
        }
        let Some((_, car, tail)) = shown else { continue };
        car.wipe(wipers, dt);
        car.place(&Stance { p: m.p, q: m.q, steer: m.steer, lean: m.lean, roll: m.roll, pitch: m.pitch }, rolled(&t.pass, m.way), &mut places);
        let haz = t.haz > 0.0 && blink;
        let l = Lights { on, brake: t.brake, left: haz, right: haz, reverse: false };
        garage.paint(car.slot, car.color, l, dirty(t.dirt), m.q.rot(V3::Y), m.p);
        car.glare(&mut lamps, m.p, m.q, l, eye.translation, e);
        car::blob(&mut lamps, &t.pass, m.p, m.q, eye.translation);
        if near == Some(i) {
            car.beam(&mut lamps.heads[1], m.p, m.q, on, e.night);
            // её слышно, и за ней тянется шлейф брызг
            passing.0 = Some(sputnik_mixer::Other { voice: sputnik_mixer::car_index(&t.pass.id), key: t.key, pos: [m.p.x, m.p.y, m.p.z], vel: [t.vel.x, t.vel.y, t.vel.z], kmh: t.v * 3.6, rpm: t.rpm, horn: t.horn > 0.0 });
        }
        if let (Some(view), Some((p, q)), Some(tail)) = (tail, m.tail, &t.tail) {
            view.place(&Stance { p, q, steer: 0.0, lean: 0.0, roll: 0.0, pitch: 0.0 }, rolled(&tail.pass, m.way), &mut places);
            garage.paint(view.slot, view.color, l, dirty(t.dirt), q.rot(V3::Y), p);
            view.glare(&mut lamps, p, q, l, eye.translation, e);
            car::blob(&mut lamps, &tail.pass, p, q, eye.translation);
        }
    }

    /* прицепы карты */
    c.shown.trailers.resize_with(c.fleet.trailers.len(), || None);
    for ((t, track), shown) in c.fleet.trailers.iter().zip(&c.trailers).zip(&mut c.shown.trailers) {
        let (pose, hung) = (track.was.mix(&track.now, mix), t.body.is_none());
        let Some(b) = body(t, &player.car) else { continue };
        let ground = pose.ground(&b.pass);
        if shown.as_ref().is_some_and(|(key, _)| *key != t.key)
            && let Some((_, old)) = shown.take()
        {
            old.free(&mut commands, garage);
        }
        if shown.is_none() {
            *shown = garage.machine(&mut commands, TRAILER, Some(t.opt), None, Some(STILL), at(ground, pose.q)).map(|m| (t.key, m));
        }
        let Some((_, view)) = shown else { continue };
        view.leg(!hung, &mut commands);
        let wheel = |name: &str| b.pass.contacts.iter().zip(&pose.wheels).find(|(c, _)| c.3.as_deref() == Some(name)).map(|(_, (dy, roll))| (clamp(*dy, -0.08, 0.1), *roll));
        view.place(&Stance { p: ground, q: pose.q, steer: 0.0, lean: 0.0, roll: 0.0, pitch: 0.0 }, wheel, &mut places);
        let l = if hung { panel.shown(&player) } else { Lights::default() };
        garage.paint(view.slot, view.color, l, dirty(t.dirt), pose.q.rot(V3::Y), ground);
        view.glare(&mut lamps, ground, pose.q, l, eye.translation, e);
        car::blob(&mut lamps, &b.pass, ground, pose.q, eye.translation);
    }

    /* стоящие */
    for o in &c.fleet.parked {
        car::blob(&mut lamps, &o.pass, o.at.p, o.at.q, eye.translation);
    }
    for key in std::mem::take(&mut c.shown.moved) {
        if let (Some((slot, e)), Some(o)) = (c.shown.parked.get(&key), c.fleet.parked.iter().find(|o| o.key == key))
            && let Ok(mut t) = places.get_mut(*e)
        {
            *t = at(o.at.p + o.at.q.rot(V3 { x: -o.pass.ox, y: 0.0, z: -o.pass.oz }), o.at.q);
            garage.moved(*slot, o.at.up, o.at.p);
        }
    }
    if std::mem::take(&mut c.shown.stale) {
        let parked = &c.fleet.parked;
        c.shown.parked.retain(|key, (slot, e)| {
            let stays = parked.iter().any(|o| o.key == *key);
            if !stays {
                commands.entity(*e).despawn();
                garage.give(*slot);
            }
            stays
        });
        for o in parked {
            if !c.shown.parked.contains_key(&o.key)
                && let Some(v) = garage.still(&mut commands, &o.pass.id, o.opt, o.paint, STILL, o.at.p, o.at.q, o.dirt)
            {
                c.shown.parked.insert(o.key, v);
            }
        }
    }
}
