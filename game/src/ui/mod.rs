//! Интерфейс: меню, пауза, настройки, гараж, приборы, карта, фоторежим, сохранение. Перенос mods/ui.js и действий из main.js.
//!
//! Все размеры в единицах `u`: `RemSize` равен одной единице, поэтому `rem(84)` это 84u. Рисунки (приборы, карты,
//! надписи с обводкой) готовит крейт sputnik_draw на процессоре.
mod control;
mod hud;
mod keep;
mod kit;
mod map;
mod pages;

pub use map::Marks;

use crate::{Baked, Mode, camera::Shoot, option};
use bevy::{prelude::*, text::DEFAULT_FONT_DATA, ui::UiSystems};
use sputnik_core::save;
use sputnik_draw::Face;
use std::{path::PathBuf, sync::Arc};

pub struct UiPlugin;
impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        let (mode, screen) = start();
        app.insert_resource(mode)
            .insert_resource(Ui::new(screen))
            .init_resource::<Settings>()
            .init_resource::<Garage>()
            .init_resource::<Unit>()
            .init_resource::<Hint>()
            .init_resource::<Marks>()
            .init_resource::<hud::Hud>()
            .init_resource::<map::Big>()
            .add_message::<Say>()
            .add_message::<Beep>()
            .add_message::<Order>()
            .add_systems(PreStartup, (fonts, map::sights, keep::restore))
            .add_systems(Startup, pages::build)
            .add_systems(PreUpdate, units.after(UiSystems::Focus))
            .add_systems(Update, (control::control, keep::apply, control::dress, hud::dials, hud::words, map::show, kit::captions, kit::paint, keep::store, flow).chain().after(Shoot))
            .add_systems(Last, keep::leave);
    }
}

/// Показанный экран.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Menu,
    Pause,
    Settings,
    Garage,
    Controls,
    Map,
    Photo,
    Fly,
    /// Приборы.
    Drive,
}
const SCREENS: usize = 9;

/// С чего начинать: меню, а с ключами `--drive`, `--shot`, `--play` сразу езда. `--screen имя` открывает нужный экран, это для снимков: menu, pause, settings, garage, controls, map, photo, fly, drive.
fn start() -> (Mode, Screen) {
    let has = |k: &str| std::env::args().any(|a| a == k);
    match option("--screen").as_deref() {
        Some("menu") => (Mode::Menu, Screen::Menu),
        Some("pause") => (Mode::Pause, Screen::Pause),
        Some("settings") => (Mode::Pause, Screen::Settings),
        Some("garage") => (Mode::Pause, Screen::Garage),
        Some("controls") => (Mode::Pause, Screen::Controls),
        Some("map") => (Mode::Map, Screen::Map),
        Some("photo") => (Mode::Photo, Screen::Photo),
        Some("fly") => (Mode::Fly, Screen::Fly),
        Some(_) => (Mode::Drive, Screen::Drive),
        None if has("--drive") || has("--shot") || has("--play") => (Mode::Drive, Screen::Drive),
        None => (Mode::Menu, Screen::Menu),
    }
}

/// Что показано и где стоит выбор.
#[derive(Resource)]
pub struct Ui {
    pub screen: Screen,
    /// Куда вернут «Назад» и Esc: меню или пауза.
    back: Screen,
    /// Откуда взлетели.
    from: Mode,
    focus: Option<Entity>,
    /// Прежний выбор в меню и в паузе.
    memo: [Option<Entity>; 2],
    /// Выбор сделан клавишами или геймпадом: видна рамка.
    keys: bool,
    /// Поставить выбор: на прежний пункт или на первый.
    aim: Option<bool>,
    hover: Option<Entity>,
    /// Нажатая мышью кнопка или ползунок.
    held: Option<Entity>,
    /// Чёрный экран после перестановки, 1..0.
    dark: f32,
    /// На этом кадре снимок: интерфейс спрятан.
    blank: bool,
    /// Небо на один кадр меняется сразу, потом явление.
    leap: Option<Option<sputnik_core::sky::Wonder>>,
    /// Проверочный снимок: без приборов и плавных появлений.
    pub still: bool,
}

impl Ui {
    fn new(screen: Screen) -> Ui {
        Ui { screen, back: if screen == Screen::Menu { Screen::Menu } else { Screen::Pause }, from: Mode::Drive, focus: None, memo: [None; 2], keys: true, aim: Some(false), hover: None, held: None, dark: 0.0, blank: false, leap: None, still: option("--shot").is_some() }
    }
    /// Видны ли приборы.
    fn dials(&self, s: &Settings) -> bool {
        self.screen == Screen::Drive && s.hud && (!self.still || option("--screen").is_some())
    }
}

/// Настройки игры: действуют сразу и сохраняются. `trees`, `grass`, `vista`, `blur`, `quality` и громкости ждут исполнителей.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Settings(pub save::Settings);

/// Цвет своей машины.
#[derive(Resource)]
pub struct Garage {
    color: String,
}
impl Default for Garage {
    fn default() -> Self {
        Garage { color: "stock".into() }
    }
}

/// Сообщение внизу экрана на 2,8 с.
#[derive(Message)]
pub struct Say(pub String);

/// Подсказка, пока условие верно: «Enter  пересесть: Нива». Подсказка о возврате на дорогу главнее.
#[derive(Resource, Default)]
pub struct Hint(pub String);

/// Звуки интерфейса: их играет звук игры.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beep {
    Hover,
    Click,
    Open,
    Shutter,
}

/// Просьбы к частям игры, у которых пока нет исполнителя.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    RadioOn,
    RadioNext,
    RadioOff,
    /// Смыть: пыль, грязь.
    Wash { dust: bool, mud: bool },
    /// -1 отцепить, 0 пустой, 1 полог, 2 тент, 3 дрова
    Trailer(i32),
}

#[derive(Resource)]
pub struct Fonts {
    handle: Handle<Font>,
    face: Arc<Face>,
}

/// На Windows системный Bahnschrift, иначе Roboto Condensed из assets/fonts.
fn fonts(mut commands: Commands, world: Res<Baked>, mut fonts: ResMut<Assets<Font>>) {
    let own = std::env::var_os("WINDIR").map(|d| PathBuf::from(d).join("Fonts/bahnschrift.ttf"));
    let spare = world.assets.join("fonts/RobotoCondensed.ttf");
    let read = |p: PathBuf| {
        let data = std::fs::read(p).ok()?;
        let face = Face::new(data.clone()).filter(|f| f.has('Я'))?;
        Some((data, face))
    };
    let (data, face) = own.into_iter().chain([spare.clone()]).find_map(read).unwrap_or_else(|| {
        error!("нет шрифта {}, русских букв в меню не будет", spare.display());
        (DEFAULT_FONT_DATA.to_vec(), Face::new(DEFAULT_FONT_DATA.to_vec()).expect("встроенный шрифт Bevy"))
    });
    commands.insert_resource(Fonts { handle: fonts.add(Font::from_bytes(data)), face: Arc::new(face) });
}

/// На паузе и под картой мир стоит: замирает общее время, от которого идут физика, погода, частицы и чужие машины.
fn flow(mode: Res<Mode>, mut time: ResMut<Time<Virtual>>) {
    let stop = matches!(*mode, Mode::Pause | Mode::Map);
    if stop != time.is_paused() {
        if stop { time.pause() } else { time.unpause() }
    }
}

/// Единица размера в логических пикселях.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Unit {
    menu: f32,
    hud: f32,
    /// Точек экрана в логическом пикселе.
    dpr: f32,
    /// Окно в точках экрана.
    size: UVec2,
}
impl Default for Unit {
    fn default() -> Self {
        Unit { menu: 1.0, hud: 1.0, dpr: 1.0, size: UVec2::new(1280, 720) }
    }
}

fn units(window: Option<Single<&Window>>, mut unit: ResMut<Unit>, mut rem: ResMut<RemSize>) {
    let Some(w) = window.filter(|w| w.physical_width() > 0 && w.physical_height() > 0) else { return };
    let k = (w.height() / 1080.0).min(w.width() / 1700.0);
    // меню может стать мельче приборов: иначе в невысоком окне нижние строки уйдут за край
    let new = Unit { menu: k.clamp(0.5, 1.6), hud: k.clamp(0.8, 1.6), dpr: w.scale_factor(), size: w.physical_size() };
    if *unit != new {
        *unit = new;
        rem.0 = new.menu;
    }
}
