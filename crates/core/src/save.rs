//! Сохранение: настройки, время, погода, машина и место. Поля те же, что в браузерной игре под ключом `sputnik2004`.
use crate::kit::clamp;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Имена вариантов в файле такие же, как в браузерной игре.
macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $($(#[$a:meta])* $var:ident = $label:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
        #[serde(rename_all = "lowercase")]
        pub enum $name { $($(#[$a])* $var),+ }
        impl $name {
            pub const ALL: &[$name] = &[$($name::$var),+];
            pub fn label(self) -> &'static str {
                match self { $($name::$var => $label),+ }
            }
        }
    };
}
choice!(
    /// Качество картинки.
    Quality { Lite = "Сверхлёгкая", Low = "Низкая", Medium = "Средняя", #[default] High = "Высокая", Ultra = "Ультра" }
);
choice!(
    /// Модели деревьев.
    Trees { #[default] Light = "Основные", Extra = "Самые лёгкие", Full = "Полные" }
);
choice!(
    /// Как растёт трава.
    Grass { #[default] Cards = "Обычная", Dense = "Очень густая", Full = "Травинками" }
);

/// Настройки игры.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub quality: Quality,
    /// Коробка: автомат или ручная.
    pub auto: bool,
    /// Минут на игровые сутки, 6..120.
    pub day_minutes: f64,
    /// Чувствительность мыши, 0,2..2.
    pub sens: f64,
    /// Громкости 0..1.
    pub vol_master: f64,
    pub vol_engine: f64,
    pub vol_nature: f64,
    pub vol_radio: f64,
    /// Приборы и карта на экране.
    pub hud: bool,
    /// Продвинутая графика.
    pub adv: bool,
    pub trees: Trees,
    pub grass: Grass,
    /// Трава до 200 метров, даль размыта.
    pub vista: bool,
    /// Сила размытия 0..1.
    pub blur: f64,
    /// Показывать кадры в секунду.
    pub fps: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { quality: Quality::High, auto: true, day_minutes: 24.0, sens: 1.0, vol_master: 0.8, vol_engine: 0.8, vol_nature: 0.8, vol_radio: 0.35, hud: true, adv: true, trees: Trees::Light, grass: Grass::Cards, vista: false, blur: 0.5, fps: false }
    }
}

impl Settings {
    fn limit(&mut self) {
        self.day_minutes = clamp(self.day_minutes, 6.0, 120.0);
        self.sens = clamp(self.sens, 0.2, 2.0);
        for v in [&mut self.vol_master, &mut self.vol_engine, &mut self.vol_nature, &mut self.vol_radio, &mut self.blur] {
            *v = clamp(*v, 0.0, 1.0);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Save {
    pub settings: Settings,
    /// Часы, 0..24.
    pub time: f64,
    /// Ключ погоды: clear, rain, storm, fog, snow.
    pub weather: String,
    pub weather_auto: bool,
    /// Пробег.
    pub km: f64,
    /// Машина, имя цвета, краска 0xRRGGBB, комплект.
    pub ride: (String, String, Option<u32>, Option<Value>),
    /// Груз прицепа: -1 нет прицепа, 0 пустой, 1 полог, 2 тент, 3 дрова.
    pub tow: i32,
    /// Дорога, метры вдоль неё, направление 1 или -1.
    pub at: (String, f64, f64),
    /// Пыль и грязь, 0..1.
    pub dirt: Option<[f64; 2]>,
}

impl Default for Save {
    fn default() -> Self {
        Save { settings: Settings::default(), time: 7.2, weather: "clear".into(), weather_auto: true, km: 214306.4, ride: ("bmw-e34-touring".into(), "stock".into(), None, None), tow: -1, at: ("trakt".into(), 40.0, 1.0), dirt: None }
    }
}

/// Берёт из `v` все поля, которые читаются, остальные остаются начальными: одна ошибка не портит весь файл.
fn gently<T: Serialize + DeserializeOwned + Default>(v: &Value) -> T {
    let mut good = serde_json::to_value(T::default()).expect("начальные значения");
    for (k, new) in v.as_object().into_iter().flatten() {
        if let Some(old) = good.get_mut(k).map(|o| std::mem::replace(o, new.clone()))
            && T::deserialize(&good).is_err()
        {
            good[k] = old;
        }
    }
    T::deserialize(&good).unwrap_or_default()
}

impl Save {
    /// `None`, если это вовсе не сохранение.
    pub fn parse(text: &[u8]) -> Option<Save> {
        let mut v: Value = serde_json::from_slice(text).ok()?;
        // настройки по одной: ошибка в одной не сбрасывает остальные
        let settings: Settings = gently(v.as_object_mut()?.get("settings").unwrap_or(&Value::Null));
        v["settings"] = serde_json::to_value(settings).ok()?;
        let mut s: Save = gently(&v);
        s.settings.limit();
        s.time = s.time.rem_euclid(24.0);
        s.km = s.km.max(0.0);
        s.tow = s.tow.clamp(-1, 3);
        s.at.2 = if s.at.2 < 0.0 { -1.0 } else { 1.0 };
        s.dirt = s.dirt.map(|d| d.map(|v| clamp(v, 0.0, 1.0)));
        Some(s)
    }

    /// Нет файла: начальные значения. Файл испорчен: он откладывается рядом с именем `save.bad.json`, игра идёт с начальных.
    pub fn load(file: &Path) -> Save {
        let Ok(text) = fs::read(file) else { return Save::default() };
        Save::parse(&text).unwrap_or_else(|| {
            let _ = fs::rename(file, file.with_extension("bad.json"));
            Save::default()
        })
    }

    /// Сначала рядом, потом на место: оборванная запись не портит прежний файл.
    pub fn store(&self, file: &Path) -> io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let new = file.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&new, file)
    }
}

/// Файл сохранения: `%APPDATA%\Sputnik2004` на Windows, иначе `~/.local/share/sputnik2004`.
pub fn file() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) { var("APPDATA")?.join("Sputnik2004") } else { var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?.join("sputnik2004") };
    Some(dir.join("save.json"))
}
