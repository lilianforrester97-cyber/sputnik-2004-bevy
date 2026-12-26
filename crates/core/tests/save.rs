//! Сохранение: круг туда и обратно, файл браузерной игры, испорченные файлы.
use sputnik_core::save::{Grass, Quality, Save, Trees};
use std::{fs, path::PathBuf};

fn place(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("save-test").join(name)
}

#[test]
fn there_and_back() {
    let f = place("krug.json");
    let mut s = Save { time: 21.5, weather: "snow".into(), weather_auto: false, km: 215000.25, ride: ("uaz469".into(), "green".into(), Some(0x25523a), None), at: ("serp".into(), 730.0, -1.0), ..Save::default() };
    s.settings.quality = Quality::Ultra;
    s.settings.grass = Grass::Dense;
    s.settings.vol_radio = 0.1;
    s.store(&f).unwrap();
    assert_eq!(Save::load(&f), s);
    // запись поверх прежней
    s.time = 3.0;
    s.store(&f).unwrap();
    assert_eq!(Save::load(&f).time, 3.0);
}

#[test]
fn from_the_browser() {
    let text = r#"{"settings":{"quality":"medium","auto":false,"dayMinutes":48,"volMaster":0.5,"volEngine":0.8,"volNature":0.8,"volRadio":0.35,"sens":1.2,"hud":true,"fps":true,"grass":"full","trees":"extra","adv":false,"vista":true,"blur":0.25},
        "trees22":1,"time":18.25,"weather":"fog","weatherAuto":false,"km":214400.7,"ride":["niva","cherry",7148578,{"rack":1}],"tow":2,"at":["trakt",1200,-1],"dirt":[0.4,0.1]}"#;
    let s = Save::parse(text.as_bytes()).unwrap();
    assert_eq!((s.settings.quality, s.settings.trees, s.settings.grass), (Quality::Medium, Trees::Extra, Grass::Full));
    assert_eq!((s.settings.day_minutes, s.settings.sens, s.settings.auto, s.settings.fps), (48.0, 1.2, false, true));
    assert_eq!((s.time, s.weather.as_str(), s.weather_auto, s.tow), (18.25, "fog", false, 2));
    assert_eq!((s.ride.0.as_str(), s.ride.2, s.at.1, s.at.2, s.dirt), ("niva", Some(0x6d1422), 1200.0, -1.0, Some([0.4, 0.1])));
}

#[test]
fn broken() {
    assert_eq!(Save::load(&place("net-takogo.json")), Save::default());
    for (name, text) in [("musor", &b"\x00\xff garbage"[..]), ("obryv", b"{\"time\": 5, \"sett"), ("pusto", b""), ("spisok", b"[1, 2]")] {
        let f = place(&format!("{name}.json"));
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, text).unwrap();
        assert_eq!(Save::load(&f), Save::default(), "{name}");
        assert!(!f.exists() && f.with_extension("bad.json").exists(), "{name}: испорченный файл отложен");
    }
    // одно плохое поле не портит остальные, числа держатся в пределах
    let s = Save::parse(r#"{"settings":{"quality":"huge","sens":99,"fps":true,"blur":"много"},"time":-1,"ride":["oka"],"km":-5,"tow":77,"at":["trakt",10,0]}"#.as_bytes()).unwrap();
    assert_eq!((s.settings.quality, s.settings.sens, s.settings.fps, s.settings.blur), (Quality::High, 2.0, true, 0.5));
    assert_eq!((s.time, s.km, s.tow, s.at.2), (23.0, 0.0, 3, 1.0));
    assert_eq!(s.ride, Save::default().ride);
}
