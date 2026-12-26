//! Чем управляют экраны: мышь, клавиши, геймпад, действия пунктов и вид выбранного.
use super::{
    Beep, Fonts, Garage, Say, Screen, Settings, Ui, Unit,
    hud::PadNote,
    keep::Keep,
    kit::{INK, Paint, RED, color, picture},
    map::{Big, Sights},
    pages::COLORS,
};
use crate::{
    Mode,
    audio::Sound,
    camera::{Eye, Rig, View},
    car::Panel,
    drive::{Land, Player},
    edit::{Editor, Wish},
    fleet::Convoy,
    light::Skies,
};
use bevy::{
    ecs::system::SystemParam,
    input::{keyboard::KeyboardInput, mouse::MouseButton},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    ui::UiGlobalTransform,
    window::WindowFocused,
};
use sputnik_core::{
    kit::clamp,
    save::{Grass, Quality, Settings as Values, Trees},
    sky::{Weather, Wonder},
};
use sputnik_draw::{Canvas, sun};
use std::path::PathBuf;

/// Что делает пункт.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Start,
    Resume,
    /// «Поехали» в гараже: из меню начать, из паузы продолжить.
    Ride,
    Open(Screen),
    Back,
    Map,
    Photo,
    Fly,
    /// Редактор карты.
    Edit,
    ToRoad,
    Restart,
    Shot,
    Time,
    /// `None`: меняется сама.
    Weather(Option<Weather>),
    View(View),
    /// Пыль, грязь.
    Wash(bool, bool),
    Wonder(Wonder),
    Radio(Tune),
    /// -1 никакого, 0 пустой, 1 полог, 2 тент, 3 дрова
    Trailer(i32),
    Car(&'static str),
    Color(&'static str),
    Set(Choice),
    Slide(Knob),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tune {
    On,
    Next,
    Off,
}

/// Настройка с выбором одного варианта.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Quality(Quality),
    Auto(bool),
    Hud(bool),
    Adv(bool),
    Trees(Trees),
    Grass(Grass),
    Vista(bool),
    Fps(bool),
}

/// Настройка ползунком.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knob {
    Day,
    Sens,
    Master,
    Engine,
    Nature,
    Radio,
    Blur,
}
impl Knob {
    /// От, до, шаг.
    fn range(self) -> [f64; 3] {
        match self {
            Knob::Day => [6.0, 120.0, 6.0],
            Knob::Sens => [0.2, 2.0, 0.05],
            _ => [0.0, 1.0, 0.05],
        }
    }
    fn get(self, s: &Values) -> f64 {
        match self {
            Knob::Day => s.day_minutes,
            Knob::Sens => s.sens,
            Knob::Master => s.vol_master,
            Knob::Engine => s.vol_engine,
            Knob::Nature => s.vol_nature,
            Knob::Radio => s.vol_radio,
            Knob::Blur => s.blur,
        }
    }
    fn set(self, s: &mut Values, v: f64) {
        let [a, b, step] = self.range();
        let v = clamp(a + ((v - a) / step).round() * step, a, b);
        *match self {
            Knob::Day => &mut s.day_minutes,
            Knob::Sens => &mut s.sens,
            Knob::Master => &mut s.vol_master,
            Knob::Engine => &mut s.vol_engine,
            Knob::Nature => &mut s.vol_nature,
            Knob::Radio => &mut s.vol_radio,
            Knob::Blur => &mut s.blur,
        } = v;
    }
    fn share(self, s: &Values) -> f32 {
        let [a, b, _] = self.range();
        ((self.get(s) - a) / (b - a)) as f32
    }
    fn label(self, s: &Values) -> String {
        let v = self.get(s);
        if self == Knob::Day { format!("{v:.0} мин") } else { format!("{:.0}%", v * 100.0) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Пункт меню со стрелкой.
    Nav,
    /// Один вариант из ряда.
    Radio,
    /// Кнопка в ряду.
    Plain,
    Slider,
    Sky,
    /// «Снимок».
    Shot,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct Item {
    pub page: Screen,
    pub order: u16,
    pub row: u16,
    pub kind: Kind,
    pub act: Act,
}

/// Стрелка пункта или черта варианта вырастает за 0,16 с.
#[derive(Component)]
pub struct Warm {
    pub t: f32,
    pub part: Entity,
    pub text: Entity,
}
#[derive(Component)]
pub struct Arrow;
/// Пройденная часть ползунка или, если `true`, бегунок.
#[derive(Component)]
pub struct Fill(pub Knob, pub bool);
/// Значение ползунка словами.
#[derive(Component)]
pub struct Level(pub Knob);
#[derive(Component)]
pub struct Clock;
/// Картинка дуги солнца на экране.
#[derive(Component)]
pub struct SkyPicture(pub Screen);

/// Всё, что меняют пункты меню.
#[derive(SystemParam)]
pub struct Game<'w> {
    ui: ResMut<'w, Ui>,
    mode: ResMut<'w, Mode>,
    settings: ResMut<'w, Settings>,
    garage: ResMut<'w, Garage>,
    keep: ResMut<'w, Keep>,
    land: Res<'w, Land>,
    sights: Res<'w, Sights>,
    big: Res<'w, Big>,
    player: ResMut<'w, Player>,
    skies: ResMut<'w, Skies>,
    rig: ResMut<'w, Rig>,
    panel: ResMut<'w, Panel>,
    say: MessageWriter<'w, Say>,
    beep: MessageWriter<'w, Beep>,
    convoy: ResMut<'w, Convoy>,
    sound: ResMut<'w, Sound>,
    editor: ResMut<'w, Editor>,
}

fn chosen(act: Act, s: &Values, sky: &Skies, rig: &Rig, pl: &Player, garage: &Garage, convoy: &Convoy) -> bool {
    match act {
        Act::Weather(None) => sky.sky.env.auto,
        Act::Weather(Some(w)) => !sky.sky.env.auto && sky.sky.env.weather == w,
        Act::View(v) => rig.view == v,
        Act::Car(id) => pl.id == id,
        Act::Color(k) => garage.color == k,
        Act::Trailer(k) => k == convoy.towed(),
        Act::Set(c) => match c {
            Choice::Quality(q) => s.quality == q,
            Choice::Auto(v) => s.auto == v,
            Choice::Hud(v) => s.hud == v,
            Choice::Adv(v) => s.adv == v,
            Choice::Trees(v) => s.trees == v,
            Choice::Grass(v) => s.grass == v,
            Choice::Vista(v) => s.vista == v,
            Choice::Fps(v) => s.fps == v,
        },
        _ => false,
    }
}


const NO_HITCH: &str = "Эта машина прицеп не возит";

impl Game<'_> {
    fn say(&mut self, s: impl Into<String>) {
        self.say.write(Say(s.into()));
    }
    fn chosen(&self, act: Act) -> bool {
        chosen(act, &self.settings, &self.skies, &self.rig, &self.player, &self.garage, &self.convoy)
    }

    fn show(&mut self, screen: Screen, mode: Mode) {
        self.ui.screen = screen;
        self.ui.aim = Some(false);
        self.ui.hover = None;
        self.ui.held = None;
        if *self.mode != mode {
            *self.mode = mode;
        }
    }
    fn drive(&mut self) {
        self.show(Screen::Drive, Mode::Drive);
    }
    /// Настройки, гараж, управление: помнят, откуда открыты.
    fn open(&mut self, screen: Screen) {
        let back = if self.ui.screen == Screen::Menu { Screen::Menu } else { Screen::Pause };
        self.ui.back = back;
        self.ui.memo[usize::from(back == Screen::Pause)] = self.ui.focus.filter(|_| self.ui.screen == back);
        let mode = if back == Screen::Menu { Mode::Menu } else { Mode::Pause };
        self.show(screen, mode);
    }
    fn back(&mut self) {
        let mode = if self.ui.back == Screen::Menu { Mode::Menu } else { Mode::Pause };
        self.show(self.ui.back, mode);
        self.ui.aim = Some(true);
    }
    fn pause(&mut self) {
        self.show(Screen::Pause, Mode::Pause);
        self.beep.write(Beep::Open);
        self.keep.soon();
    }
    /// Машину переставили: чёрный экран светлеет.
    fn moved(&mut self) {
        self.ui.dark = 1.0;
        self.drive();
    }
    /// Из полёта и редактора: туда, откуда взлетели.
    fn land(&mut self) {
        if self.ui.from == Mode::Menu { self.show(Screen::Menu, Mode::Menu) } else { self.drive() }
    }
    /// Поставить машину на ближайшую дорогу, на 16 м раньше места.
    fn goto(&mut self, x: f64, z: f64) {
        let map = &self.land.map;
        let (r, s) = map.nearest(x, z);
        let road = &map.roads[r];
        let s = if road.closed { s - 16.0 } else { clamp(s - 16.0, 8.0, road.len - 10.0) };
        self.player.car.place(map, r, s, road.kind.lane, 1.0);
        self.player.snap();
        self.moved();
    }
    fn time(&mut self, h: f64) {
        self.skies.sky.env.time = h.rem_euclid(24.0);
        self.skies.skip = 0.0;
        self.panel.auto_lights = true;
    }
    /// Погода меняется сразу, а на следующем кадре можно вызвать явление.
    fn leap(&mut self, w: Option<Wonder>) {
        self.skies.sky.fast = true;
        self.ui.leap = Some(w);
    }
    fn hour(&mut self) {
        self.skies.skip += 1.0;
        self.hour_said();
    }
    fn hour_said(&mut self) {
        let t = self.skies.sky.env.time + self.skies.skip;
        self.say(sun::clock(t));
    }

    /// Другая машина на том же месте.
    fn seat(&mut self, id: &str) {
        let Some(pass) = self.land.cars.get(id).cloned() else { return };
        if self.player.id == id {
            return;
        }
        let name = if self.convoy.change(&mut self.player, pass) { self.player.car.pass.name.clone() } else { NO_HITCH.into() };
        self.garage.color = "stock".into();
        self.say(name);
        self.keep.soon();
    }

    fn set(&mut self, c: Choice) {
        let s = &mut self.settings.0;
        match c {
            Choice::Quality(v) => s.quality = v,
            Choice::Auto(v) => s.auto = v,
            Choice::Hud(v) => s.hud = v,
            Choice::Adv(v) => s.adv = v,
            Choice::Trees(v) => s.trees = v,
            Choice::Grass(v) => s.grass = v,
            Choice::Vista(v) => s.vista = v,
            Choice::Fps(v) => s.fps = v,
        }
        match c {
            Choice::Quality(v) => self.say(format!("Графика: {}", v.label().to_lowercase())),
            Choice::Adv(v) => self.say(format!("Продвинутая графика: {}", if v { "включена" } else { "выключена" })),
            Choice::Trees(v) => self.say(match v {
                Trees::Full => "Деревья: полные",
                Trees::Light => "Деревья: основные, вдвое легче полных",
                Trees::Extra => "Деревья: самые лёгкие",
            }),
            Choice::Grass(v) => self.say(match v {
                Grass::Full => "Трава: травинками",
                Grass::Cards => "Трава: обычная",
                Grass::Dense => "Трава: очень густая",
            }),
            Choice::Vista(v) => self.say(format!("Дальняя трава и размытие: {}", if v { "включены" } else { "выключены" })),
            _ => {}
        }
    }

    fn run(&mut self, act: Act) {
        match act {
            Act::Start => {
                self.beep.write(Beep::Open);
                self.rig.snap = true;
                self.moved();
            }
            Act::Resume => self.drive(),
            Act::Ride if self.ui.back == Screen::Menu => self.run(Act::Start),
            Act::Ride => self.drive(),
            Act::Open(s) => self.open(s),
            Act::Back => self.back(),
            Act::Map => {
                self.beep.write(Beep::Open);
                self.show(Screen::Map, Mode::Map);
            }
            Act::Photo => self.show(Screen::Photo, Mode::Photo),
            Act::Fly => {
                self.ui.from = if *self.mode == Mode::Menu { Mode::Menu } else { Mode::Drive };
                self.show(Screen::Fly, Mode::Fly);
            }
            Act::Edit => {
                // из полёта возвращаются туда же, откуда взлетели
                if *self.mode != Mode::Fly {
                    self.ui.from = if *self.mode == Mode::Menu { Mode::Menu } else { Mode::Drive };
                }
                self.show(Screen::Edit, Mode::Edit);
            }
            Act::ToRoad => {
                self.player.to_road(&self.land.map);
                self.moved();
            }
            Act::Restart => {
                self.player.car.place(&self.land.map, 0, 40.0, 1.78, 1.0);
                self.player.snap();
                self.time(7.2);
                let env = &mut self.skies.sky.env;
                (env.weather, env.wet, env.snow_cover) = (Weather::Clear, 0.0, 0.0);
                self.leap(None);
                self.moved();
            }
            Act::Weather(None) => self.skies.sky.env.auto = true,
            Act::Weather(Some(w)) => (self.skies.sky.env.weather, self.skies.sky.env.auto) = (w, false),
            Act::View(v) => (self.rig.view, self.rig.snap) = (v, true),
            Act::Wash(dust, mud) => {
                self.convoy.wash(&mut self.player, dust, mud);
                self.keep.soon();
            }
            Act::Radio(t) => {
                match t {
                    Tune::On => self.sound.radio(true),
                    Tune::Off => self.sound.radio(false),
                    Tune::Next => _ = self.sound.next(),
                }
                let s = self.sound.station();
                self.say(if s.is_empty() { "Радио выключено" } else { s });
            }
            Act::Trailer(k) => {
                if self.convoy.give(&mut self.player, &self.land.map, k) {
                    self.player.snap();
                    self.keep.soon();
                } else {
                    self.say(NO_HITCH);
                }
            }
            Act::Wonder(w) => {
                self.time(if w == Wonder::Bow { 16.6 } else { 23.4 });
                let env = &mut self.skies.sky.env;
                (env.weather, env.rain) = (Weather::Clear, 0.0);
                self.leap(Some(w));
                self.drive();
                self.say(match w {
                    Wonder::Bow => "Радуга: посмотрите спиной к солнцу",
                    Wonder::Stars => "Звездопад",
                    Wonder::Aurora => "Сияние: смотрите на север",
                });
            }
            Act::Car(id) => self.seat(id),
            Act::Color(k) => {
                self.garage.color = k.into();
                self.player.ride.paint = COLORS.iter().find(|c| c.0 == k).and_then(|c| c.2);
                self.keep.soon();
            }
            Act::Set(c) => self.set(c),
            Act::Shot | Act::Time | Act::Slide(_) => {}
        }
    }

    /// Ползунок или солнце на шаг в сторону.
    fn nudge(&mut self, act: Act, d: f64) {
        match act {
            Act::Slide(k) => {
                let v = k.get(&self.settings) + d * k.range()[2];
                k.set(&mut self.settings.0, v);
            }
            Act::Time => self.time(sun::nudge(self.skies.sky.env.time, d)),
            _ => {}
        }
    }
    /// То же мышью: `x` от 0 до 1 вдоль поля.
    fn drag(&mut self, act: Act, x: f32) {
        match act {
            Act::Slide(k) => {
                // середина бегунка шириной 7 идёт по дорожке 330
                let t = ((x * 330.0 - 3.5) / 323.0).clamp(0.0, 1.0) as f64;
                let [a, b, _] = k.range();
                let was = k.get(&self.settings);
                let mut new = self.settings.0.clone();
                k.set(&mut new, a + (b - a) * t);
                if k.get(&new) != was {
                    self.settings.0 = new;
                }
            }
            Act::Time => self.time(sun::hour(x)),
            _ => {}
        }
    }
}

/// Геймпад в меню: первый повтор через 0,38 с, дальше каждые 0,11 с; A и B не повторяются.
pub struct Hold {
    wait: f32,
    held: bool,
}
impl Default for Hold {
    fn default() -> Self {
        Hold { wait: 0.0, held: true }
    }
}

#[derive(SystemParam)]
pub struct Hands<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    pads: Query<'w, 's, &'static Gamepad>,
    typed: MessageReader<'w, 's, KeyboardInput>,
    focus: MessageReader<'w, 's, WindowFocused>,
    window: Option<Single<'w, 's, &'static Window>>,
}

/// Что нажали в меню за кадр.
#[derive(Default)]
struct Moves {
    dx: i32,
    dy: i32,
    yes: bool,
    no: bool,
}

pub fn control(mut commands: Commands, mut g: Game, mut hands: Hands, time: Res<Time<Real>>, items: Items, eye: Single<&Transform, With<Eye>>, mut hold: Local<Hold>) {
    let dt = time.delta_secs();
    if g.ui.blank {
        g.ui.blank = false;
    }
    if g.ui.dark > 0.0 {
        g.ui.dark = (g.ui.dark - dt * 1.8).max(0.0);
    }
    // небо сменилось сразу, теперь можно вызвать явление
    if let Some(w) = g.ui.leap.take() {
        g.skies.sky.fast = false;
        if let Some(w) = w {
            g.skies.sky.call(w);
        }
    }
    let mut moves = Moves::default();
    let control = hands.keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::AltLeft, KeyCode::AltRight, KeyCode::SuperLeft, KeyCode::SuperRight]);
    for k in hands.typed.read().filter(|k| k.state.is_pressed() && !control) {
        match k.key_code {
            KeyCode::ArrowUp => moves.dy = -1,
            KeyCode::ArrowDown => moves.dy = 1,
            KeyCode::ArrowLeft => moves.dx = -1,
            KeyCode::ArrowRight => moves.dx = 1,
            KeyCode::Tab => moves.dy = if hands.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) { -1 } else { 1 },
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if !k.repeat => moves.yes = true,
            KeyCode::Escape if !k.repeat => moves.no = true,
            _ => {}
        }
    }
    let lost = hands.focus.read().any(|f| !f.focused);
    let hit = |k: KeyCode| !control && hands.keys.just_pressed(k);
    let pad = hands.pads.iter().next();
    let button = |b: GamepadButton| pad.is_some_and(|p| p.just_pressed(b));

    let screen = g.ui.screen;
    let mut shot = false;
    match screen {
        Screen::Drive => {
            hold.held = true;
            driving(&mut g, &hit, &button);
            // замер идёт и без внимания к окну
            if lost && *g.mode == Mode::Drive && !g.ui.still && !std::env::args().any(|a| a == "--probe") {
                g.pause();
            }
        }
        Screen::Map => {
            hold.held = true;
            let click = hands.mouse.just_released(MouseButton::Left).then(|| hands.window.as_ref()?.physical_cursor_position()).flatten();
            if hit(KeyCode::KeyM) || hit(KeyCode::Escape) || button(GamepadButton::East) || button(GamepadButton::Select) {
                g.drive();
            } else if let Some(p) = click
                && let Some(at) = hands.window.as_ref().and_then(|w| g.big.pick(&g.sights, p / w.physical_size().as_vec2()))
            {
                g.beep.write(Beep::Click);
                g.goto(at[0], at[1]);
            }
        }
        Screen::Photo => {
            hold.held = true;
            shot = hit(KeyCode::Enter) || button(GamepadButton::South);
            if hit(KeyCode::KeyP) || hit(KeyCode::Escape) || button(GamepadButton::East) {
                g.drive();
            }
        }
        Screen::Fly => {
            hold.held = true;
            if hit(KeyCode::KeyT) {
                g.hour_said();
            }
            if hit(KeyCode::Enter) {
                let at = eye.translation;
                g.goto(at.x as f64, at.z as f64);
            } else if hit(KeyCode::Tab) || hit(KeyCode::F2) {
                g.run(Act::Edit);
            } else if hit(KeyCode::KeyI) || hit(KeyCode::Escape) || button(GamepadButton::East) {
                g.land();
            }
        }
        Screen::Edit => {
            hold.held = true;
            // клавиши и мышь разбирает edit, сюда приходит только уход с экрана
            match g.editor.wish.take() {
                Some(Wish::Fly) => g.show(Screen::Fly, Mode::Fly),
                Some(Wish::Leave) => g.land(),
                Some(Wish::Drive(x, z)) => g.goto(x, z),
                None => {}
            }
        }
        _ => {
            if let Some(p) = pad {
                poll(p, &mut hold, dt, &mut moves);
            }
            menu(&mut g, &moves, &items);
        }
    }
    // мышь только на том экране, с которого начался кадр
    if g.ui.screen == screen && !matches!(screen, Screen::Drive | Screen::Map | Screen::Fly | Screen::Edit) {
        shot |= pointer(&mut g, &hands, &items);
    }
    if shot && screen == Screen::Photo {
        take(&mut commands, &mut g);
    }
}

/// Клавиши в езде. Фары, поворотники, время, погоду, камеру и возврат на дорогу по клавишам ведут свои модули.
fn driving(g: &mut Game, hit: &impl Fn(KeyCode) -> bool, button: &impl Fn(GamepadButton) -> bool) {
    let manual = !g.settings.auto;
    for (k, b, d) in [(KeyCode::KeyZ, GamepadButton::LeftTrigger, -1), (KeyCode::KeyV, GamepadButton::RightTrigger, 1)] {
        if manual && (hit(k) || button(b)) {
            g.player.car.change(d);
        }
    }
    if hit(KeyCode::KeyT) {
        g.hour_said();
    }
    if button(GamepadButton::DPadUp) {
        g.hour();
    }
    if button(GamepadButton::DPadDown) {
        let w = g.skies.sky.env.weather.next();
        g.run(Act::Weather(Some(w)));
    }
    if hit(KeyCode::KeyG) || button(GamepadButton::DPadDown) {
        g.say(g.skies.sky.env.weather.name());
    }
    if button(GamepadButton::West) {
        (g.panel.lights, g.panel.auto_lights) = ((g.panel.lights + 1) % 3, false);
    }
    if button(GamepadButton::DPadLeft) {
        (g.panel.left, g.panel.right) = (!g.panel.left, false);
    }
    if button(GamepadButton::DPadRight) {
        (g.panel.left, g.panel.right) = (false, !g.panel.right);
    }
    if hit(KeyCode::KeyU) {
        // сам переключатель в light.rs
        g.set(Choice::Adv(g.skies.adv));
    }
    if hit(KeyCode::KeyO) {
        g.set(Choice::Vista(!g.settings.vista));
    }
    if hit(KeyCode::KeyJ) {
        g.set(Choice::Trees(match g.settings.trees {
            Trees::Light => Trees::Extra,
            Trees::Extra => Trees::Full,
            Trees::Full => Trees::Light,
        }));
    }
    if hit(KeyCode::KeyK) {
        g.set(Choice::Grass(match g.settings.grass {
            Grass::Cards => Grass::Dense,
            // травинки по одной ещё не перенесены
            Grass::Dense | Grass::Full => Grass::Cards,
        }));
    }
    if hit(KeyCode::Escape) || button(GamepadButton::Start) {
        g.pause();
    } else if hit(KeyCode::KeyM) || button(GamepadButton::Select) {
        g.run(Act::Map);
    } else if hit(KeyCode::KeyP) {
        g.run(Act::Photo);
    } else if hit(KeyCode::KeyI) {
        g.run(Act::Fly);
    } else if hit(KeyCode::Tab) || hit(KeyCode::F2) {
        g.run(Act::Edit);
    } else if hit(KeyCode::KeyY) {
        g.beep.write(Beep::Open);
        g.open(Screen::Garage);
    }
}

fn poll(p: &Gamepad, hold: &mut Hold, dt: f32, m: &mut Moves) {
    use GamepadButton::*;
    let stick = p.left_stick();
    let side = |less: GamepadButton, more: GamepadButton, v: f32| i32::from(p.pressed(more) || v > 0.6) - i32::from(p.pressed(less) || v < -0.6);
    let (dx, dy) = (side(DPadLeft, DPadRight, stick.x), side(DPadUp, DPadDown, -stick.y));
    let (yes, no) = (p.pressed(South), p.pressed(East));
    if !yes && !no && dx == 0 && dy == 0 {
        *hold = Hold { wait: 0.0, held: false };
        return;
    }
    hold.wait -= dt;
    if hold.held && (yes || no || hold.wait > 0.0) {
        return;
    }
    hold.wait = if hold.held { 0.11 } else { 0.38 };
    hold.held = true;
    if yes {
        m.yes = true;
    } else if no {
        m.no = true;
    } else if dy != 0 {
        m.dy = dy;
    } else {
        m.dx = dx;
    }
}

type Items<'w, 's> = Query<'w, 's, (Entity, &'static Item, &'static ComputedNode, &'static UiGlobalTransform)>;

/// Пункты экрана по порядку.
fn list(items: &Items, page: Screen) -> Vec<(Entity, Item)> {
    let mut all: Vec<_> = items.iter().filter(|q| q.1.page == page).map(|q| (q.0, *q.1)).collect();
    all.sort_by_key(|q| q.1.order);
    all
}

fn menu(g: &mut Game, m: &Moves, items: &Items) {
    let all = list(items, g.ui.screen);
    // в ряду вариантов доступен только выбранный, а если не выбран никакой, то первый
    let row = |r: u16| all.iter().filter(move |q| q.1.row == r);
    let reach: Vec<_> = all.iter().filter(|q| q.1.kind != Kind::Radio || g.chosen(q.1.act) || (!row(q.1.row).any(|o| g.chosen(o.1.act)) && row(q.1.row).next().is_some_and(|f| f.0 == q.0))).copied().collect();
    if let Some(old) = g.ui.aim.take() {
        let memo = g.ui.memo[usize::from(g.ui.screen == Screen::Pause)].filter(|e| old && reach.iter().any(|q| q.0 == *e));
        g.ui.focus = memo.or(reach.first().map(|q| q.0));
    }
    let now = g.ui.focus.and_then(|f| all.iter().find(|q| q.0 == f)).copied();
    if m.dy != 0 && !reach.is_empty() {
        let n = reach.len() as i32;
        let i = now.and_then(|f| reach.iter().position(|q| q.0 == f.0)).map_or(0, |i| (i as i32 + m.dy).rem_euclid(n));
        g.ui.focus = Some(reach[i as usize].0);
        g.ui.keys = true;
        g.beep.write(Beep::Hover);
    } else if m.dx != 0
        && let Some((e, item)) = now
    {
        g.ui.keys = true;
        match item.kind {
            Kind::Slider | Kind::Sky => g.nudge(item.act, m.dx as f64),
            Kind::Radio | Kind::Plain => {
                let own: Vec<_> = row(item.row).copied().collect();
                let i = own.iter().position(|q| q.0 == e).unwrap_or(0) as i32;
                let next = own[(i + m.dx).rem_euclid(own.len() as i32) as usize];
                g.ui.focus = Some(next.0);
                g.beep.write(if item.kind == Kind::Radio { Beep::Click } else { Beep::Hover });
                if item.kind == Kind::Radio {
                    g.run(next.1.act);
                }
            }
            _ => {}
        }
    } else if m.yes
        && let Some((_, item)) = now
    {
        g.ui.keys = true;
        g.beep.write(Beep::Click);
        g.run(item.act);
    } else if m.no {
        match g.ui.screen {
            Screen::Menu => {}
            Screen::Pause => {
                g.beep.write(Beep::Click);
                g.drive();
            }
            _ => {
                g.beep.write(Beep::Click);
                g.back();
            }
        }
    }
}

/// Мышь: наведение, нажатие, перетаскивание. Возвращает, нажат ли «Снимок».
fn pointer(g: &mut Game, hands: &Hands, items: &Items) -> bool {
    let Some(at) = hands.window.as_ref().and_then(|w| w.physical_cursor_position()) else {
        g.ui.hover = None;
        return false;
    };
    let under = items.iter().find(|q| q.1.page == g.ui.screen && q.2.contains_point(*q.3, at));
    let over = under.map(|q| q.0);
    if over != g.ui.hover {
        g.ui.hover = over;
        if let Some((e, item, ..)) = under {
            if !matches!(item.kind, Kind::Slider | Kind::Sky) {
                g.beep.write(Beep::Hover);
            }
            if matches!(item.kind, Kind::Nav | Kind::Plain) {
                (g.ui.focus, g.ui.keys) = (Some(e), false);
            }
        }
    }
    if hands.mouse.just_pressed(MouseButton::Left) {
        g.ui.held = over;
        if let Some((e, item, ..)) = under
            && item.kind != Kind::Shot
        {
            (g.ui.focus, g.ui.keys) = (Some(e), false);
        }
    }
    let Some((e, item, node, place)) = g.ui.held.and_then(|h| items.get(h).ok()) else { return false };
    let slides = matches!(item.kind, Kind::Slider | Kind::Sky);
    if slides && hands.mouse.pressed(MouseButton::Left) && let Some(p) = node.normalize_point(*place, at) {
        g.drag(item.act, p.x + 0.5);
    }
    if !hands.mouse.just_released(MouseButton::Left) {
        return false;
    }
    g.ui.held = None;
    if slides {
        g.beep.write(Beep::Click);
    } else if over == Some(e) {
        if item.kind == Kind::Shot {
            return true;
        }
        g.beep.write(Beep::Click);
        g.run(item.act);
    }
    false
}

/// Папка «Снимки» рядом с программой, а если туда нельзя писать, рядом с сохранением.
fn album() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("Снимки")));
    let spare = sputnik_core::save::file().and_then(|p| Some(p.parent()?.join("Снимки")));
    [beside, spare].into_iter().flatten().find(|d| std::fs::create_dir_all(d).is_ok() && std::fs::metadata(d).is_ok_and(|m| !m.permissions().readonly()))
}

/// Снимок без интерфейса: на этот кадр он прячется.
fn take(commands: &mut Commands, g: &mut Game) {
    g.beep.write(Beep::Shutter);
    let env = &g.skies.sky.env;
    let name = format!("sputnik-2004-{}-{}", sun::clock(env.time).replace(':', "-"), env.weather.id());
    let Some(dir) = album() else { return g.say("Снимок не сохранён: нет папки, куда можно писать") };
    let Some(path) = (1..1000).map(|i| dir.join(if i == 1 { format!("{name}.png") } else { format!("{name}-{i}.png") })).find(|p| !p.exists()) else { return };
    g.ui.blank = true;
    commands.spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>, mut say: MessageWriter<Say>| {
        // непрозрачность в снимке не нужна
        let done = shot.image.clone().try_into_dynamic().map_err(|e| e.to_string()).and_then(|i| i.to_rgb8().save(&path).map_err(|e| e.to_string()));
        say.write(Say(match done {
            Ok(()) => format!("Снимок: {}", path.display()),
            Err(e) => format!("Снимок не сохранён: {e}"),
        }));
    });
}

/// Вид пунктов: стрелка, черта, рамка, ползунки, подписи со значениями.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn dress(
    ui: Res<Ui>,
    time: Res<Time<Real>>,
    unit: Res<Unit>,
    fonts: Res<Fonts>,
    (settings, skies, rig, player, garage, convoy): (Res<Settings>, Res<Skies>, Res<Rig>, Res<Player>, Res<Garage>, Res<Convoy>),
    pads: Query<&Gamepad>,
    mut images: ResMut<Assets<Image>>,
    mut items: Query<(Entity, &Item, &mut Node, Option<&mut Warm>, Option<&mut Outline>)>,
    mut parts: Query<&mut Node, (Without<Item>, Without<Fill>)>,
    mut fills: Query<(&Fill, &mut Node), Without<Item>>,
    mut paints: Query<&mut Paint>,
    mut texts: Query<(&mut Text, Option<&Level>, Has<PadNote>), Or<(With<Level>, With<Clock>, With<PadNote>)>>,
    mut arrows: Query<&mut ImageNode, (With<Arrow>, Without<SkyPicture>)>,
    mut suns: Query<(&SkyPicture, &mut ImageNode), Without<Arrow>>,
    mut sun_was: Local<Option<(Screen, i64, bool)>>,
) {
    let step = if ui.still { 1.0 } else { time.delta_secs() / 0.16 };
    let screen = ui.screen;
    let mut ring = false;
    for (e, item, mut node, warm, outline) in &mut items {
        if item.page != screen {
            continue;
        }
        let picked = ui.focus == Some(e);
        let hot = ui.hover == Some(e) || (picked && ui.keys);
        ring |= item.kind == Kind::Sky && picked && ui.keys;
        if let Some(mut o) = outline {
            let c = if picked && ui.keys { color(INK, 1.0) } else { Color::NONE };
            if o.color != c {
                o.color = c;
            }
        }
        let Some(mut warm) = warm else { continue };
        let nav = item.kind == Kind::Nav;
        let on = if nav { hot } else { chosen(item.act, &settings, &skies, &rig, &player, &garage, &convoy) };
        if nav {
            let left = if hot { rem(44) } else { px(0) };
            if node.padding.left != left {
                node.padding.left = left;
            }
        } else if let Ok(mut p) = paints.get_mut(warm.text) {
            let k = if on || hot { 1.0 } else { 0.8 };
            if p.k != k {
                p.k = k;
            }
        }
        let t = (warm.t + if on { step } else { -step }).clamp(0.0, 1.0);
        if warm.t != t {
            warm.t = t;
            if let Ok(mut n) = parts.get_mut(warm.part) {
                n.width = if nav { rem(30.0 * t) } else { percent(100.0 * t) };
            }
        }
    }

    if unit.is_changed() {
        let k = unit.menu * unit.dpr;
        let mut c = Canvas::scaled((30.0 * k).ceil().max(1.0) as u32, (4.0 * k).ceil().max(1.0) as u32, k);
        c.fill(&sputnik_draw::canvas::poly(&[[0.0, 0.0], [30.0, 2.0], [0.0, 4.0]], true), RED);
        let image = images.add(picture(&c));
        for mut a in &mut arrows {
            a.image = image.clone();
        }
    }
    if matches!(screen, Screen::Drive | Screen::Map | Screen::Photo | Screen::Fly | Screen::Edit) {
        *sun_was = None;
        return;
    }
    for (f, mut node) in &mut fills {
        let t = f.0.share(&settings);
        let (left, width) = if f.1 { (rem(323.0 * t), rem(7)) } else { (px(0), percent(100.0 * t)) };
        if node.left != left || node.width != width {
            (node.left, node.width) = (left, width);
        }
    }
    let now = skies.sky.env.time;
    for (mut text, level, note) in &mut texts {
        let s = match level {
            Some(l) => l.0.label(&settings),
            None if note => if pads.is_empty() { "Геймпад можно подключить в любой момент." } else { "Геймпад подключён." }.into(),
            None => sun::clock(now),
        };
        if text.0 != s {
            text.0 = s;
        }
    }
    let key = (screen, (now * 250.0).round() as i64, ring);
    if unit.is_changed() || *sun_was != Some(key) {
        *sun_was = Some(key);
        for (_, mut image) in suns.iter_mut().filter(|s| s.0.0 == screen) {
            let k = unit.menu * unit.dpr;
            let size = [(sun::W + sun::PAD * 2.0) * k, sun::H * k].map(|v| v.round().max(1.0) as u32);
            image.image = images.add(picture(&sun::draw(size[0], size[1], k, now as f32, ring, &fonts.face)));
        }
    }
}
