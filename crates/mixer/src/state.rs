//! Что микшер получает от игры каждый кадр. Всё копируется целиком, без ссылок: структура уходит в поток звука.
pub use sputnik_core::map::Surface;

/// Режим игры; карта, правка и полёт для звука то же, что езда.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    Menu,
    Pause,
    Photo,
    #[default]
    Drive,
}

/// Ползунки 0..1. Дорога сидит на `engine`, а не на `nature`: так в игре.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Volume {
    pub master: f64,
    pub engine: f64,
    pub nature: f64,
    pub radio: f64,
}
impl Default for Volume {
    fn default() -> Self {
        Volume { master: 0.8, engine: 0.8, nature: 0.8, radio: 0.35 }
    }
}

/// Камера.
#[derive(Clone, Copy, Debug)]
pub struct Ear {
    pub pos: [f64; 3],
    pub dir: [f64; 3],
    pub hood: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Wheel {
    pub ground: bool,
    pub slip: f64,
    pub surface: Surface,
}

/// Своя машина.
#[derive(Clone, Copy, Debug)]
pub struct Car {
    /// Голос, см. `car_index`.
    pub voice: u8,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub kmh: f64,
    pub rpm: f64,
    pub red: f64,
    /// -1 задняя, 0 нейтраль, 1.. вперёд
    pub gear: i8,
    pub throttle: f64,
    pub slip: f64,
    /// Сила удара 0..1 за этот кадр.
    pub hit: f64,
    /// На сколько м/с вертикальная скорость изменилась за 1/60 с: стук подвески.
    pub jolt: f64,
    pub engine: bool,
    pub horn: bool,
    /// Горит лампа поворотника.
    pub blink: bool,
    /// 0 выключены, 1, 2
    pub wipers: u8,
    pub wheels: [Wheel; 4],
}

/// Ближайшая чужая машина.
#[derive(Clone, Copy, Debug)]
pub struct Other {
    pub voice: u8,
    /// Номер машины: при смене голос начинается заново.
    pub key: u32,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub kmh: f64,
    pub rpm: f64,
    pub horn: bool,
}

/// Погода и время, имена как в `sky::Env`.
#[derive(Clone, Copy, Debug)]
pub struct Air {
    pub time: f64,
    pub night: f64,
    pub rain: f64,
    pub snow: f64,
    pub wet: f64,
    pub snow_cover: f64,
    pub wind: f64,
    /// Через сколько секунд дойдёт гром; больше нуля один кадр.
    pub thunder_in: f64,
}

/// Что рядом, 0..1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Near {
    pub river: f64,
    pub village: f64,
    pub forest: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct State {
    /// Секунд с прошлого кадра.
    pub dt: f64,
    pub mode: Mode,
    /// Окно свёрнуто: звук гаснет и микшер стоит.
    pub off: bool,
    pub volume: Volume,
    /// Номер станции, None выключено.
    pub radio: Option<u8>,
    pub ear: Ear,
    pub car: Car,
    pub other: Option<Other>,
    pub air: Air,
    pub near: Near,
}

impl Default for State {
    /// BMW стоит на асфальте, ясный день, камера сзади.
    fn default() -> Self {
        State {
            dt: 1.0 / 60.0,
            mode: Mode::Drive,
            off: false,
            volume: Volume::default(),
            radio: Some(0),
            ear: Ear { pos: [-6.0, 1.9, 0.0], dir: [1.0, 0.0, 0.0], hood: false },
            car: Car {
                voice: 0,
                pos: [0.0; 3],
                vel: [0.0; 3],
                kmh: 0.0,
                rpm: 800.0,
                red: 6000.0,
                gear: 0,
                throttle: 0.0,
                slip: 0.0,
                hit: 0.0,
                jolt: 0.0,
                engine: true,
                horn: false,
                blink: false,
                wipers: 0,
                wheels: [Wheel { ground: true, slip: 0.0, surface: Surface::Asphalt }; 4],
            },
            other: None,
            air: Air { time: 13.0, night: 0.0, rain: 0.0, snow: 0.0, wet: 0.0, snow_cover: 0.0, wind: 0.0, thunder_in: 0.0 },
            near: Near::default(),
        }
    }
}

/// Звуки меню и кнопок.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ui {
    Click,
    Hover,
    Open,
    Shutter,
}

/// Посылка из игры в поток звука.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Msg {
    State(State),
    Ui(Ui),
}
