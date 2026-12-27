//! Редактор карты: клавиши, мышь, сохранение. Сами правки в sputnik_core::editor, на экран их переносит stage.rs, панель в ui/editor.rs.
mod stage;

use crate::{
    Baked, Mode,
    camera::{Eye, Rig, Shoot},
    drive::{Land, Player, in_mode},
    fauna::Wild,
    fleet::Convoy,
    light::Skies,
    option,
    ui::{Say, Sights},
};
use bevy::{ecs::system::SystemParam, input::mouse::AccumulatedMouseScroll, prelude::*};
use serde::Deserialize;
use serde_json::Value;
use sputnik_core::{
    data::Layout,
    editor::{Desk, Found, Ray, Rec, Site, What},
    edits::{self, Karta, World, floor_at, round, size_of},
    fauna::Herd,
    fleet::Stand,
    kit::clamp,
    lawn::Bans,
    map::Map,
    models::{Bounds, Models},
    relief::Relief,
    save,
    vec::v3,
};
use sputnik_draw::sun;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub struct EditPlugin;
impl Plugin for EditPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<stage::Stage>()
            // begin может разрезать забор: номера препятствий считаются раньше
            .add_systems(Startup, (stage::prepare, begin).chain())
            .add_systems(Update, (hands.run_if(in_mode(Mode::Edit)), stage::mirror, keep).chain().after(Asked).before(Shoot))
            .add_systems(Update, stage::outline.after(Shoot))
            // world.json прочитали все, кому он нужен: дальше это лишние мегабайты
            .add_systems(PostStartup, |mut w: ResMut<Baked>| w.about = Value::Null)
            .add_systems(Last, leave);
    }
}

/// К концу этого набора панель передала свои просьбы и знает, где курсор.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Asked;

/// Куда уйти с экрана: этим занят ui::control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Fly,
    Leave,
    /// Поставить машину на ближайшую дорогу и ехать.
    Drive(f64, f64),
}

/// Ползунок панели.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Turn,
    Size,
    Height,
    Pitch,
    Heads,
    Brush,
    Hour,
}
impl Slider {
    /// От, до, шаг.
    pub fn range(self) -> [f64; 3] {
        match self {
            Slider::Turn => [0.0, 359.0, 1.0],
            Slider::Size => [20.0, 400.0, 1.0],
            Slider::Height => [-6.0, 15.0, 0.05],
            Slider::Pitch => [-45.0, 45.0, 1.0],
            Slider::Heads => [1.0, 20.0, 1.0],
            Slider::Brush => [2.0, 60.0, 1.0],
            Slider::Hour => [0.0, 23.9, 0.1],
        }
    }
}

/// Просьба панели или клавиши.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Undo,
    Redo,
    Save,
    Copy,
    Kill,
    Flat,
    /// Поставить или снять галочку «Ровная земля».
    Pad,
    Other,
    Around,
    Wipe(bool),
    /// Кисть берёт и камни с мелочью.
    Deep(bool),
    Slide(Slider, f64),
    /// Ползунок отпустили: движение стало одним шагом истории.
    Settle,
    Choose(String, Value),
    Start(What, String),
    /// Перелететь к месту с таким номером.
    Go(usize),
    Reset,
    Restart,
    Leave(Wish),
}

/// Чем занята мышь.
#[derive(Default, Clone, Copy, Debug)]
enum Hand {
    #[default]
    Free,
    /// Тащит выбранное: какая запись, откуда, на сколько курсор мимо её середины, сдвинулась ли.
    Drag { i: usize, from: Vec2, off: [f64; 2], go: bool },
    /// Крутит камеру; empty: щёлкнули левой по пустому месту.
    Turn { from: Vec2, empty: bool },
    Paint,
}

#[derive(Resource)]
pub struct Editor {
    pub desk: Desk,
    pub todo: Vec<Do>,
    pub wish: Option<Wish>,
    /// Курсор над панелью.
    pub over: bool,
    /// Печатают в строке поиска.
    pub typing: bool,
    /// В этом кадре клавиши достались строке поиска, даже если Enter её закрыл.
    pub deaf: bool,
    /// Пусто: проверочный запуск или файл не прочитан, писать нельзя.
    pub file: Option<PathBuf>,
    /// Место кисти на земле.
    pub brush: Option<[f64; 2]>,
    note: String,
    hand: Hand,
    /// Удерживают Z X R F + −.
    held: bool,
    /// Секунд без новых правок.
    pub quiet: f32,
}

/// Правки ложатся поверх готовой карты до того, как её кто-нибудь прочитал.
pub fn lay(assets: &Path, layout: Layout, map: &mut Map) -> io::Result<(World, Models, Editor, Relief)> {
    let read = |n: &str| -> io::Result<Value> { Ok(serde_json::from_slice(&fs::read(assets.join("world").join(n))?)?) };
    let fixed = read("fixed.json").ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let mut world = World { layout, about: read("world.json")?, bans: Bans::deserialize(&read("cards.json")?)?, fixed };
    let models = Models::load(assets)?;
    // снимки и проверочные заезды от правок не зависят; `--karta файл` читает и пишет другой файл
    let probe = ["--shot", "--drive", "--place"].iter().any(|k| option(k).is_some());
    let own = || save::file().filter(|_| !probe).map(|f| f.with_file_name("karta.json"));
    let mut file = option("--karta").map(PathBuf::from).or_else(own);
    let mut note = String::new();
    let karta = match file.as_deref().map(Karta::load) {
        Some(Ok(k)) => k,
        Some(Err(e)) => {
            note = format!("Файл карты не прочитан: {e}");
            // файл есть, но не открылся: не затирать
            file = file.filter(|f| !f.exists());
            Karta::default()
        }
        None => Karta::default(),
    };
    let mut laid = edits::apply(map, &models, &mut world, &karta);
    let relief = std::mem::take(&mut laid.relief);
    if !karta.is_empty() {
        println!("правки карты: найдено {}, не нашлось {}, уже стояли {}, клеток рельефа построено заново {}", laid.found, laid.lost, laid.twice, relief.new.len());
    }
    if !note.is_empty() {
        eprintln!("{note}");
    }
    let editor = Editor { desk: Desk::new(karta, laid), todo: Vec::new(), wish: None, over: false, typing: false, deaf: false, file, brush: None, note, hand: Hand::Free, held: false, quiet: 0.0 };
    Ok((world, models, editor, relief))
}

/// Запуск сразу в полёте или редакторе: `--at x,y,z,поворот,наклон`, иначе камера позади машины. На снимке выбран ближайший дом.
fn begin(mode: Res<Mode>, world: Res<Baked>, land: Res<Land>, pl: Res<Player>, mut rig: ResMut<Rig>, mut ed: ResMut<Editor>, mut say: MessageWriter<Say>) {
    if !ed.note.is_empty() {
        say.write(Say(ed.note.clone()));
    }
    if !matches!(*mode, Mode::Edit | Mode::Fly) {
        return;
    }
    let at: Option<Vec<f64>> = option("--at").and_then(|v| v.split(',').map(|n| n.parse().ok()).collect());
    if let Some([x, y, z, yaw, pitch]) = at.as_deref() {
        rig.fly_to(*mode, v3(*x, *y, *z), *yaw, *pitch);
        return;
    }
    let (p, f) = (pl.car.p, pl.car.f);
    rig.fly_to(*mode, v3(p.x - f.x * 16.0, p.y + 9.0, p.z - f.z * 16.0), (-f.x).atan2(-f.z), -0.3);
    if *mode == Mode::Edit && option("--shot").is_some() {
        let ahead = [p.x + f.x * 14.0, p.z + f.z * 14.0];
        let far = |i: &usize| {
            let q = world.layout.place(*i).pos;
            (q[0] as f64 - ahead[0]).hypot(q[2] as f64 - ahead[1])
        };
        let site = Site { map: &land.map, layout: &world.layout, models: &world.models };
        if let Some(i) = world.layout.kinds.iter().filter(|k| k.cls == "big").flat_map(|k| k.start..k.start + k.count).min_by(|a, b| far(a).total_cmp(&far(b))) {
            let i = ed.desk.lift(site, i as u32);
            ed.desk.pick(vec![i]);
            // дом чуть левее середины кадра: справа панель
            let r = &ed.desk.recs[i];
            let (dx, dz) = (r.now.x - p.x, r.now.z - p.z);
            let l = dx.hypot(dz).max(1.0);
            let back = (24.0 - l).max(0.0) / l;
            let at = v3(p.x - dx * back, p.y + 8.0, p.z - dz * back);
            rig.fly_to(*mode, at, (-dx).atan2(-dz) - 0.14, (r.y + 1.5 - at.y).atan2(l.max(24.0)));
        }
    }
}

/// Всё, что стоит на карте.
#[derive(SystemParam)]
pub struct Around<'w> {
    pub world: Res<'w, Baked>,
    land: Res<'w, Land>,
    convoy: Res<'w, Convoy>,
    wild: Res<'w, Wild>,
    sights: Res<'w, Sights>,
}
impl Around<'_> {
    fn site(&self) -> Site<'_> {
        Site { map: &self.land.map, layout: &self.world.layout, models: &self.world.models }
    }
    /// Что под лучом: предмет, машина или зверь.
    fn hit(&self, desk: &mut Desk, ray: &Ray) -> Option<usize> {
        let site = self.site();
        let max = ray.ground(site.map).map_or(1500.0, |g| (g[2] + 1.2).min(1500.0));
        let found = desk.hit(site, ray, max);
        let mut far = found.map_or(max, |f| f.1);
        let mut guest = None;
        for o in &self.convoy.fleet.parked {
            let size = [o.pass.length, o.pass.height, o.pass.width];
            let r = Rec::car(Some(o.key), &o.pass.id, &o.pass.name, o.at.p.arr(), o.yaw, size, o.paint, o.opt);
            if let Some(t) = ray.block(o.at.p.arr(), o.yaw, &r.body, far) {
                (far, guest) = (t, Some(r));
            }
        }
        for o in self.wild.fauna.all.iter().filter(|o| o.seen()) {
            let (c, r) = self.wild.ball(o, site.map);
            if let Some(t) = ray.ball(c, (r * 0.8).max(0.3)).filter(|t| *t < far) {
                (far, guest) = (t, Some(self.herd(o.herd())));
            }
        }
        match (guest, found) {
            (Some(r), _) => Some(desk.guest(r)),
            (None, Some((Found::Place(p), _))) => Some(desk.lift(site, p)),
            (None, Some((Found::Rec(i), _))) => Some(i),
            (None, None) => None,
        }
    }
    fn herd(&self, i: usize) -> Rec {
        let h = &self.wild.fauna.herds[i];
        Rec::herd(Some(i as u32), h, self.beast(&h.id), floor_at(&self.land.map, h.x, h.z))
    }
    /// Имя зверя.
    pub fn beast<'a>(&'a self, id: &'a str) -> &'a str {
        self.world.models.all.iter().find(|m| m.id == id).map_or(id, |m| &m.name)
    }
    /// Новая машина или стадо там, куда смотрит камера.
    fn new(&self, what: What, id: &str, at: [f64; 2], yaw: f64) -> Option<Rec> {
        let y = floor_at(&self.land.map, at[0], at[1]);
        if what == What::Car {
            let p = self.land.cars.get(id)?;
            return Some(Rec::car(None, id, &p.name, [at[0], y, at[1]], yaw, [p.length, p.height, p.width], None, None));
        }
        let one = ["bear", "cat", "dog", "fox", "snow_leopard"].contains(&id);
        let near = ["chicken", "goose", "cat", "dog"].contains(&id);
        let h = Herd { id: id.into(), n: if one { 1 } else { 5 }, x: at[0], z: at[1], r: if near { 5.0 } else { 14.0 }, pen: 0 };
        Some(Rec::herd(None, &h, self.beast(id), y))
    }
}

impl Editor {
    /// Записать файл карты.
    fn store(&mut self, a: &Around) -> Result<(), String> {
        let hung = |d: &Desk, what: What, tie: u32| d.recs.iter().any(|r| r.what == what && r.ghost && r.tie == Some(tie));
        let cars = a.convoy.fleet.parked.iter().filter(|o| !hung(&self.desk, What::Car, o.key));
        let cars = cars.map(|o| Stand { id: o.pass.id.clone(), x: round(o.at.p.x, 100.0), z: round(o.at.p.z, 100.0), yaw: round(o.yaw, 1000.0), paint: o.paint, opt: o.opt.map(|k| vec![k]) }).collect();
        let herds = a.wild.fauna.herds.iter().enumerate().filter(|(i, h)| h.n > 0 && !hung(&self.desk, What::Herd, *i as u32));
        let herds = herds.map(|(_, h)| Herd { x: round(h.x, 100.0), z: round(h.z, 100.0), ..h.clone() }).collect();
        let karta = self.desk.karta(cars, herds);
        self.quiet = 0.0;
        if let Some(f) = &self.file {
            karta.store(f).map_err(|e| format!("Карта не записана в {}: {e}", f.display()))?;
        }
        self.desk.saved = true;
        Ok(())
    }

    /// Чему равен ползунок у первого выбранного.
    pub fn level(&self, s: Slider, hour: f64) -> f64 {
        let r = self.desk.sel.first().map(|i| &self.desk.recs[*i].now);
        let of = |f: fn(&sputnik_core::editor::State) -> f64| r.map_or(0.0, f);
        match s {
            Slider::Turn => of(|r| r.ry.to_degrees().round().rem_euclid(360.0)),
            Slider::Size => of(|r| (size_of(r.s) * 100.0).round()),
            Slider::Height => of(|r| r.dy),
            Slider::Pitch => of(|r| r.pitch.to_degrees().round()),
            Slider::Heads => of(|r| r.n as f64),
            Slider::Brush => self.desk.brush.round(),
            Slider::Hour => hour,
        }
    }
    fn slide(&mut self, site: Site, s: Slider, v: f64) {
        let d = &mut self.desk;
        if s == Slider::Brush {
            d.brush = v;
            return;
        }
        let Some(r) = d.sel.first().map(|i| d.recs[*i].now.clone()) else { return };
        d.begin();
        match s {
            Slider::Turn => {
                let a = v.to_radians() - r.ry;
                d.turn(site, a.sin().atan2(a.cos()), 1.0);
            }
            Slider::Size => d.turn(site, 0.0, v / 100.0 / size_of(r.s).max(1e-6)),
            Slider::Height => d.each(site, |o| o.dy += v - r.dy),
            Slider::Pitch => d.each(site, |o| o.pitch = v.to_radians()),
            Slider::Heads => d.set(site, d.sel[0], |o| o.n = v as usize),
            Slider::Brush | Slider::Hour => {}
        }
    }
}

/// Ввод: клавиши, просьбы панели и мышь.
#[allow(clippy::too_many_arguments)]
fn hands(
    (keys, mouse, wheel): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseScroll>),
    time: Res<Time<Real>>,
    window: Option<Single<&Window>>,
    eye: Single<(&Camera, &GlobalTransform), With<Eye>>,
    a: Around,
    mut ed: ResMut<Editor>,
    mut rig: ResMut<Rig>,
    mut skies: ResMut<Skies>,
    mut say: MessageWriter<Say>,
    mut exit: MessageWriter<AppExit>,
) {
    let ed = &mut *ed;
    let site = a.site();
    let mut tell = |s: String| _ = say.write(Say(s));
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let mut todo = std::mem::take(&mut ed.todo);
    rig.deaf = ed.deaf;

    /* клавиши */
    if !ed.deaf {
        let hit = |k: KeyCode| keys.just_pressed(k);
        if ctrl {
            for (k, d) in [(KeyCode::KeyZ, if shift { Do::Redo } else { Do::Undo }), (KeyCode::KeyY, Do::Redo), (KeyCode::KeyS, Do::Save)] {
                if hit(k) {
                    todo.push(d);
                }
            }
        } else {
            let list = [(KeyCode::Tab, Do::Leave(Wish::Fly)), (KeyCode::F2, Do::Leave(Wish::Fly)), (KeyCode::Enter, Do::Leave(Wish::Drive(rig.p.x, rig.p.z))), (KeyCode::Delete, Do::Kill), (KeyCode::Backspace, Do::Kill), (KeyCode::KeyC, Do::Copy), (KeyCode::KeyG, Do::Flat), (KeyCode::KeyV, Do::Other), (KeyCode::KeyB, Do::Wipe(!ed.desk.wipe))];
            todo.extend(list.into_iter().filter(|(k, _)| hit(*k)).map(|(_, d)| d));
            if hit(KeyCode::KeyT) {
                skies.skip += 1.0;
                tell(sun::clock(skies.sky.env.time + skies.skip));
            }
            if hit(KeyCode::Escape) {
                if !ed.desk.ghost.is_empty() {
                    ed.desk.stop();
                } else if ed.desk.wipe {
                    ed.desk.wipe = false;
                } else if !ed.desk.sel.is_empty() {
                    ed.desk.pick(Vec::new());
                } else {
                    todo.push(Do::Leave(Wish::Leave));
                }
            }
            held(ed, site, &keys, time.delta_secs_f64().min(0.1));
        }
    }

    for d in todo {
        match d {
            Do::Undo | Do::Redo => {
                let back = d == Do::Undo;
                if !ed.desk.undo(site, back) {
                    tell(if back { "Отменять больше нечего" } else { "Возвращать нечего" }.into());
                }
            }
            Do::Save => tell(ed.store(&a).map_or_else(|e| e, |_| "Карта сохранена".into())),
            Do::Copy => {
                if ed.desk.copy() {
                    tell(HANG.into());
                }
            }
            Do::Kill => match ed.desk.kill(site) {
                0 => {}
                1 => tell("Удалено. Ctrl+Z вернёт".into()),
                n => tell(format!("Удалено: {n}")),
            },
            Do::Flat => ed.desk.flat(site),
            Do::Pad => ed.desk.level(site),
            Do::Other => {
                if !ed.desk.sel.is_empty() && !ed.desk.other(site) {
                    tell("Других готовых вариантов этой модели нет".into());
                }
            }
            Do::Around => ed.desk.around(site),
            // «Двигать» при выключенной кисти ничего не меняет
            Do::Wipe(on) if on == ed.desk.wipe => {}
            Do::Wipe(on) => {
                ed.desk.stop();
                ed.desk.pick(Vec::new());
                ed.desk.wipe = on;
            }
            Do::Deep(on) => ed.desk.deep = on,
            Do::Slide(Slider::Hour, v) => (skies.sky.env.time, skies.skip) = (v, 0.0),
            Do::Slide(s, v) => ed.slide(site, s, v),
            Do::Settle => ed.desk.end(),
            Do::Choose(k, v) => ed.desk.choose(site, &k, &v),
            Do::Start(what, id) => {
                let ready = if what == What::Model {
                    ed.desk.start_model(site, &id, rig.fly_yaw)
                } else {
                    let f = eye.1.forward();
                    let ray = Ray { o: rig.p.arr(), d: f.to_array().map(f64::from) };
                    let at = ray.ground(site.map).map_or([rig.p.x, rig.p.z], |g| [g[0], g[1]]);
                    a.new(what, &id, at, rig.fly_yaw).map(|r| ed.desk.start_guest(r)).is_some()
                };
                if ready {
                    tell(HANG.into());
                }
            }
            Do::Go(i) => {
                if let Some(p) = a.sights.places.get(i) {
                    let y = floor_at(site.map, p.x, p.z + 46.0).max(floor_at(site.map, p.x, p.z)) + 26.0;
                    rig.fly_to(Mode::Edit, v3(p.x, y, p.z + 46.0), 0.0, -0.5);
                }
            }
            Do::Reset | Do::Restart => {
                let done = match (&ed.file, d == Do::Reset) {
                    (Some(f), true) => Karta::default().store(f).map_err(|e| e.to_string()),
                    _ => ed.store(&a),
                };
                match done.and_then(|_| again(&rig)) {
                    Ok(()) => {
                        // дальше этот запуск в файл не пишет
                        (ed.file, ed.desk.saved) = (None, true);
                        exit.write(AppExit::Success);
                    }
                    Err(e) => tell(format!("Не вышло перезапустить: {e}")),
                }
            }
            Do::Leave(w) => {
                ed.desk.stop();
                ed.hand = Hand::Free;
                (rig.turn, rig.deaf, ed.typing) = (false, false, false);
                if w != Wish::Fly {
                    ed.desk.pick(Vec::new());
                    if !ed.desk.saved {
                        tell(ed.store(&a).map_or_else(|e| e, |_| "Карта сохранена".into()));
                    }
                }
                ed.wish = Some(w);
                return;
            }
        }
    }

    /* мышь */
    let Some(at) = window.as_ref().and_then(|w| w.cursor_position()) else {
        ed.brush = None;
        return;
    };
    let ray = eye.0.viewport_to_world(eye.1, at).ok().map(|r| Ray { o: r.origin.to_array().map(f64::from), d: r.direction.to_array().map(f64::from) });
    let Some(ray) = ray else { return };
    let ground = || ray.ground(site.map).filter(|g| g[2] < 1600.0);
    let busy = !matches!(ed.hand, Hand::Free);
    if mouse.just_pressed(MouseButton::Left) && !ed.over && !busy {
        if !ed.desk.ghost.is_empty() {
            if let Some(g) = ground() {
                ed.desk.follow(site, g[0], g[1]);
            }
            ed.desk.drop(site, shift);
        } else if ed.desk.wipe {
            ed.hand = Hand::Paint;
        } else if let Some(i) = a.hit(&mut ed.desk, &ray) {
            let had = ed.desk.sel.contains(&i);
            if shift {
                ed.desk.toggle(i);
            } else if !had {
                ed.desk.pick(vec![i]);
            }
            if ed.desk.sel.contains(&i) {
                let r = &ed.desk.recs[i].now;
                // издалека курсор может быть далеко от корня модели: тогда она прыгает под него
                let off = ground().map(|g| [g[0] - r.x, g[1] - r.z]).filter(|o| o[0].hypot(o[1]) <= 12.0).unwrap_or_default();
                ed.hand = Hand::Drag { i, from: at, off, go: false };
            }
        } else {
            ed.hand = Hand::Turn { from: at, empty: true };
        }
    }
    if mouse.just_pressed(MouseButton::Right) && !ed.over && !busy {
        ed.hand = Hand::Turn { from: at, empty: false };
    }

    ed.brush = None;
    if ed.desk.wipe && !ed.over && !matches!(ed.hand, Hand::Turn { .. }) {
        ed.brush = ground().map(|g| [g[0], g[1]]);
    }
    if !ed.desk.ghost.is_empty() && !ed.over && !busy && let Some(g) = ground() {
        ed.desk.follow(site, g[0], g[1]);
    }
    match &mut ed.hand {
        Hand::Drag { i, from, off, go } => {
            if !*go && from.distance(at) >= 5.0 {
                *go = true;
                ed.desk.begin();
            }
            if *go && let Some(g) = ground() {
                let r = &ed.desk.recs[*i].now;
                let (dx, dz) = (g[0] - off[0] - r.x, g[1] - off[1] - r.z);
                ed.desk.carry(site, dx, dz);
            }
        }
        Hand::Paint => {
            if let Some([x, z]) = ed.brush {
                ed.desk.sweep(site, x, z);
            }
        }
        _ => {}
    }
    if !mouse.any_pressed([MouseButton::Left, MouseButton::Right]) {
        match std::mem::take(&mut ed.hand) {
            Hand::Drag { go: true, .. } => ed.desk.end(),
            Hand::Paint => {
                if let Some(n) = ed.desk.lay() {
                    tell(format!("Убрано: {n}"));
                }
            }
            Hand::Turn { from, empty: true } if from.distance(at) < 4.0 && !shift => ed.desk.pick(Vec::new()),
            _ => {}
        }
    }
    rig.turn = matches!(ed.hand, Hand::Turn { .. });
    if wheel.delta.y != 0.0 && !ed.over {
        let s = wheel.delta.y.signum() as f64;
        if ed.desk.wipe {
            ed.desk.brush = clamp(ed.desk.brush * (1.0 + s * 0.12), 2.0, 60.0);
        } else {
            rig.speed = clamp(rig.speed * 1.18f64.powf(s), 2.0, 400.0);
        }
    }
}

const HANG: &str = "Щелчок ставит, Shift+щелчок ставит ещё, Esc отменяет";

/// Удерживаемые Z X, R F, + − крутят, поднимают и меняют размер. Всё удержание это один шаг истории.
fn held(ed: &mut Editor, site: Site, keys: &ButtonInput<KeyCode>, dt: f64) {
    let k = |c: KeyCode| f64::from(u8::from(keys.pressed(c)));
    let fast = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) { 3.0 } else { 1.0 };
    let a = (k(KeyCode::KeyZ) - k(KeyCode::KeyX)) * 1.4 * fast * dt;
    let h = (k(KeyCode::KeyR) - k(KeyCode::KeyF)) * 1.6 * fast * dt;
    let s = ((k(KeyCode::Equal) + k(KeyCode::NumpadAdd) - k(KeyCode::Minus) - k(KeyCode::NumpadSubtract)) * 0.7 * dt).exp();
    if !ed.desk.sel.is_empty() && (a != 0.0 || h != 0.0 || s != 1.0) {
        ed.desk.begin();
        ed.desk.turn(site, a, s);
        if h != 0.0 {
            ed.desk.each(site, |o| o.dy += h);
        }
        ed.held = true;
    } else if ed.held && !matches!(ed.hand, Hand::Drag { .. }) {
        ed.held = false;
        ed.desk.end();
    }
}

/// Игра запускается заново на том же месте: трава, портреты леса и карта берут правки только при запуске.
fn again(rig: &Rig) -> Result<(), String> {
    let mut args: Vec<String> = Vec::new();
    let mut skip = false;
    for a in std::env::args().skip(1) {
        if !std::mem::take(&mut skip) && !matches!(a.as_str(), "--screen" | "--at") {
            args.push(a);
        } else {
            skip = matches!(a.as_str(), "--screen" | "--at");
        }
    }
    let at = [rig.p.x, rig.p.y, rig.p.z, rig.fly_yaw, rig.fly_pitch].map(|v| format!("{v:.3}")).join(",");
    args.extend(["--screen".into(), "edit".into(), "--at".into(), at]);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).args(args).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Сохраняется само через 1,5 с после последней правки.
fn keep(time: Res<Time<Real>>, a: Around, mut ed: ResMut<Editor>, mut say: MessageWriter<Say>) {
    if ed.desk.saved || ed.desk.moving() {
        return;
    }
    ed.quiet += time.delta_secs();
    if ed.quiet > 1.5
        && let Err(e) = ed.store(&a)
    {
        // не повторять каждые полторы секунды
        ed.quiet = -30.0;
        say.write(Say(e));
    }
}

/// Закрыли окно.
fn leave(mut exit: MessageReader<AppExit>, a: Around, mut ed: ResMut<Editor>) {
    if exit.read().next().is_some() && !ed.desk.saved {
        ed.desk.stop();
        if let Err(e) = ed.store(&a) {
            warn!("{e}");
        }
    }
}

/// Коробка модели словами: «Ширина 4,1, длина 8,2, высота 3 м».
pub fn sizes(b: &Bounds, s: [f64; 3]) -> String {
    let f = |i: usize| {
        let v = (b.hi[i] - b.lo[i]) * s[i].abs();
        if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") }.replace('.', ",")
    };
    format!("Ширина {}, длина {}, высота {} м", f(0), f(2), f(1))
}
