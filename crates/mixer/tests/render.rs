//! Сверка самого звука: те же сцены, что сыграл audio.js в браузере (tools/export/audio-render.mjs), 48 кГц, без устройства.
use serde_json::Value;
use sputnik_mixer::{
    Bank, Mixer, Mode, Other, State, car_index,
    node::{Kind, coef},
    state::Surface,
};
use std::{path::PathBuf, sync::Arc};

const FS: f64 = 48000.0;
const STEP: usize = 1024;

fn bank() -> Arc<Bank> {
    Arc::new(Bank::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio")).unwrap())
}

fn go(s: &mut State, rpm: f64, gas: f64, kmh: f64, gear: i8) {
    (s.car.rpm, s.car.throttle, s.car.kmh, s.car.gear) = (rpm, gas, kmh, gear);
}

type Set = fn(&mut State, f64, usize);
/// Имя, станция радио, что меняется; `t` время, `k` номер шага. Менять только вместе с audio-render.mjs.
const SCENES: [(&str, Option<u8>, Set); 17] = [
    ("idle", None, |_, _, _| {}),
    ("full3000", None, |s, _, _| go(s, 3000.0, 1.0, 60.0, 2)),
    ("coast3000", None, |s, _, _| go(s, 3000.0, 0.0, 60.0, 2)),
    ("full6000", None, |s, _, _| go(s, 6000.0, 1.0, 100.0, 3)),
    ("sweep", None, |s, t, _| go(s, 900.0 + 700.0 * t, 0.8, 10.0 + 12.0 * t, 2)),
    ("jumps", None, |s, t, _| {
        s.car.voice = car_index("vaz2109");
        s.air.time = 0.0;
        let (rpm, gas) = if t < 1.5 { (4600.0, 1.0) } else if t < 3.0 { (2300.0, 0.0) } else if t < 4.5 { (900.0, 0.0) } else { (5200.0, 1.0) };
        go(s, rpm, gas, 0.0, 0);
    }),
    ("gravel", None, |s, _, _| {
        go(s, 2000.0, 0.5, 50.0, 2);
        s.car.wheels.iter_mut().for_each(|w| w.surface = Surface::Gravel);
    }),
    ("horn", None, |s, t, _| s.car.horn = t > 2.0 && t < 3.0),
    ("slide", None, |s, _, _| {
        go(s, 4000.0, 0.7, 70.0, 2);
        s.car.slip = 0.7;
    }),
    ("storm", None, |s, _, k| {
        s.mode = Mode::Menu;
        (s.air.rain, s.air.wind, s.air.wet, s.near.forest) = (0.9, 0.8, 1.0, 0.5);
        s.air.thunder_in = if k == 60 { 1.0 } else { 0.0 };
    }),
    ("blizzard", None, |s, _, _| {
        s.mode = Mode::Menu;
        (s.air.snow, s.air.wind, s.air.snow_cover) = (1.0, 0.9, 1.0);
    }),
    ("dawn", None, |s, _, _| {
        s.mode = Mode::Menu;
        (s.air.time, s.near.forest, s.near.river, s.near.village) = (7.0, 1.0, 0.4, 1.0);
    }),
    ("meet", None, |s, t, _| {
        go(s, 2600.0, 0.3, 60.0, 3);
        s.car.vel = [16.0, 0.0, 0.0];
        s.other = Some(Other { voice: car_index("zil130"), key: 1, pos: [120.0 - 40.0 * t, 0.0, -3.0], vel: [-24.0, 0.0, 0.0], kmh: 86.0, rpm: 2300.0, horn: t > 2.0 && t < 2.6 });
    }),
    ("swap", None, |s, t, _| {
        if t > 2.5 {
            s.car.voice = car_index("uralmoto");
        }
        go(s, 1800.0, 0.4, 0.0, 0);
    }),
    ("chuya", Some(0), |s, _, _| s.mode = Mode::Menu),
    ("volna", Some(1), |s, _, _| s.mode = Mode::Menu),
    ("night", Some(2), |s, _, _| s.mode = Mode::Menu),
];

fn play(bank: &Arc<Bank>, frames: usize, radio: Option<u8>, set: Set) -> Vec<f32> {
    let mut m = Mixer::new(bank.clone(), FS);
    let mut out = vec![0.0f32; frames * 2];
    for (k, part) in out.chunks_mut(STEP * 2).enumerate() {
        let t = (k * STEP) as f64 / FS;
        let mut s = State { dt: STEP as f64 / FS, radio, ..State::default() };
        (s.car.rpm, s.car.red) = (760.0, 6650.0);
        set(&mut s, t, k);
        m.update(&s);
        m.render(part);
    }
    out
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}
fn rms(x: impl Iterator<Item = f64>) -> f64 {
    let (s, n) = x.fold((0.0, 0), |(s, n), v| (s + v * v, n + 1));
    (s / f64::from(n)).sqrt()
}

#[test]
fn scenes_match_browser() {
    let g: Value = serde_json::from_str(include_str!("golden/render.json")).unwrap();
    let bank = bank();
    // целые записи из браузера, если их оставили при выгрузке: для подробного разбора
    let full = std::env::var("SPUTNIK_FULL").ok().map(PathBuf::from);
    let mut bad = Vec::new();
    for (name, radio, set) in SCENES {
        let q = &g["scenes"][name];
        let x = play(&bank, q["frames"].as_u64().unwrap() as usize, radio, set);
        assert!(x.iter().all(|v| v.is_finite()), "{name}: не число");
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= 0.881, "{name}: пик {peak}");
        // громкость кусками по 0,25 с
        let w = FS as usize / 4;
        let mut worst = 0.0f64;
        for (i, r) in q["rms"].as_array().unwrap().iter().enumerate() {
            for c in 0..2 {
                let ours = rms(x[i * w * 2..(i + 1) * w * 2].iter().skip(c).step_by(2).map(|v| *v as f64));
                let game = r[c].as_f64().unwrap();
                if game > 1e-3 {
                    worst = worst.max((db(ours) - db(game)).abs());
                }
            }
        }
        // отрывки отсчёт за отсчётом: насколько ошибка тише самого звука
        let (mut e, mut p) = (0.0, 0.0);
        for part in q["parts"].as_array().unwrap() {
            let a = part[0].as_u64().unwrap() as usize * 2;
            for (i, v) in part[1].as_array().unwrap().iter().enumerate() {
                let v = v.as_f64().unwrap();
                e += (x[a + i] as f64 - v).powi(2);
                p += v * v;
            }
        }
        let snr = 10.0 * (p / e.max(1e-20)).log10();
        println!("{name:>10}: громкость {:.1} дБ, пик {peak:.3}, наибольшая разница кусков {worst:.3} дБ, ошибка отсчётов тише звука на {snr:.1} дБ", db(rms(x.iter().map(|v| *v as f64))));
        if let Some(f) = full.as_ref().and_then(|d| std::fs::read(d.join(format!("{name}.f32"))).ok()) {
            let game: Vec<f32> = f.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            for (k, (a, b)) in x.chunks(FS as usize * 2).zip(game.chunks(FS as usize * 2)).enumerate() {
                let e = rms(a.iter().zip(b).map(|(a, b)| (*a - *b) as f64));
                let kink = |x: &[f32]| x.windows(5).fold(0.0f32, |m, w| m.max((w[0] - 2.0 * w[2] + w[4]).abs()));
                print!(" {k}с {:.0}/{:.0} излом {:.4}/{:.4}", db(rms(b.iter().map(|v| *v as f64))), db(e), kink(a), kink(b));
            }
            println!();
        }
        if worst > 0.2 || snr < 20.0 {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "разошлись: {bad:?}");
}

#[test]
fn filters_match_browser() {
    let g: Value = serde_json::from_str(include_str!("golden/render.json")).unwrap();
    let mut worst = 0.0f64;
    for q in g["filters"].as_array().unwrap() {
        let n = |k: &str| q[k].as_f64().unwrap();
        let kind = match q["type"].as_str().unwrap() {
            "lowpass" => Kind::Low,
            "highpass" => Kind::High,
            "bandpass" => Kind::Band,
            _ => Kind::Peak(n("db")),
        };
        let [b0, b1, b2, a1, a2] = coef(kind, n("f"), n("q"), FS);
        for (f, m) in g["at"].as_array().unwrap().iter().zip(q["m"].as_array().unwrap()) {
            let w = std::f64::consts::TAU * f.as_f64().unwrap() / FS;
            let abs = |c: [f64; 3]| (c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos()).hypot(c[1] * w.sin() + c[2] * (2.0 * w).sin());
            let d = db(abs([b0, b1, b2]) / abs([1.0, a1, a2])) - db(m.as_f64().unwrap());
            worst = worst.max(d.abs());
        }
    }
    println!("отклик фильтров: наибольшая разница с браузером {worst:e} дБ");
    assert!(worst < 1e-3);
}
