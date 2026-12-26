//! Сверка неба и погоды с браузерной версией: 70 неподвижных кадров, 30 минут живого хода и гроза.
use serde_json::Value;
use sputnik_core::sky::{Look, Sky, Weather, Wonder, caps};

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn list(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().flat_map(list).collect(),
        v => vec![n(v)],
    }
}

#[derive(Default)]
struct Worst(f64, String);
impl Worst {
    fn see(&mut self, name: &str, row: &Value, ours: &[f64]) {
        let game = list(&row[name]);
        assert_eq!(game.len(), ours.len(), "{name}");
        for (i, (a, b)) in ours.iter().zip(&game).enumerate() {
            let d = (a - b).abs() / b.abs().max(1.0);
            if d > self.0 || d.is_nan() {
                *self = Worst(d, format!("{name}[{i}] в {} ч, {} с, {}: Rust {a}, игра {b}", row["time"], row["t"], row["weather"]));
            }
        }
    }
}

fn check(s: &Sky, row: &Value, w: &mut Worst) {
    let (q, e, r) = (&s.light, &s.env, &s.wonders);
    assert_eq!(row["weather"], e.weather.id(), "погода на {} с", e.t);
    for (name, v) in [("sun_dir", q.sun_dir), ("sun", q.sun), ("amb", q.amb), ("amb_g", q.amb_g), ("top", q.top), ("hor", q.hor), ("ss", q.ss), ("glow", q.glow), ("sway", q.sway), ("moon", q.moon), ("ja", r.ja)] {
        w.see(name, row, &v);
    }
    #[rustfmt::skip]
    w.see("k", row, &[q.haze_k, q.fog_k, q.fog_y, q.fog_h, q.cloud_sh, q.pud, q.cover, q.sun_on, e.rain, e.snow, e.wind, e.cloud, e.fog, e.wet, e.snow_cover, e.pud, e.flash, e.thunder_in, e.night, e.sun_el, e.bow, r.aurora]);
    w.see("off", row, &q.cloud_off);
    w.see("wind", row, &q.wind);
    w.see("mood", row, &[e.mood.shade.as_slice(), &e.mood.light, &[e.mood.contrast]].concat());
    w.see("ma", row, r.ma.as_flattened());
    w.see("mb", row, r.mb.as_flattened());
    w.see("jb", row, &r.jb);
    let c: Vec<f64> = [0, 7, 40, 74].iter().flat_map(|i| s.clouds.get(*i)).flat_map(|c| [c.x, c.y, c.z, c.scale, c.ry, c.k]).collect();
    w.see("clouds", row, &c);
}

fn look(x: f64) -> Look {
    Look { x, dir: [0.6, 0.0, -0.8], menu: false }
}

#[test]
fn sky_matches() {
    let g: Value = serde_json::from_str(include_str!("golden/sky.json")).unwrap();

    let mut w = Worst::default();
    for row in g["still"].as_array().unwrap() {
        let mut s = Sky::new("sky");
        s.env.weather = Weather::by_id(row["weather"].as_str().unwrap()).unwrap();
        s.env.time = n(&row["time"]);
        s.env.auto = false;
        s.update(0.0, look(120.0));
        check(&s, row, &mut w);
    }
    println!("сразу целевая погода: {:e} {}", w.0, w.1);
    assert!(w.0 < 1e-12, "{}", w.1);

    let mut w = Worst::default();
    let rows = g["live"].as_array().unwrap();
    let mut s = Sky::new("sky-live");
    s.update(0.0, look(0.0));
    s.fast = false;
    let dt = 0.05;
    for i in 0..36000 {
        s.env.t += dt;
        s.env.time = (s.env.time + dt * 24.0 / (24.0 * 60.0)) % 24.0;
        if i == 30000 {
            s.call(Wonder::Stars);
        }
        if i == 30400 {
            s.call(Wonder::Aurora);
        }
        s.update(dt, look(i as f64 * 0.02));
        if i % 120 == 7 {
            check(&s, &rows[i / 120], &mut w);
        }
    }
    println!("30 минут хода: {:e} {}", w.0, w.1);
    assert!(w.0 < 1e-9, "{}", w.1);

    let mut w = Worst::default();
    let mut s = Sky::new("sky-storm");
    s.fast = false;
    s.env.weather = Weather::Storm;
    s.env.auto = false;
    s.env.time = 15.0;
    for (i, _) in (0..3600).enumerate() {
        s.env.t += 1.0 / 60.0;
        s.update(1.0 / 60.0, look(0.0));
        if i % 20 == 0 {
            check(&s, &g["storm"][i / 20], &mut w);
        }
    }
    println!("гроза: {:e} {}", w.0, w.1);
    assert!(w.0 < 1e-9, "{}", w.1);

    // шапки над вершинами
    let game = g["caps"].as_array().unwrap();
    let ours = caps(1500.0 / n(&game[0][3]));
    assert_eq!(ours.len(), game.len());
    for (a, b) in ours.iter().zip(game) {
        for (x, y) in [a.x, a.y, a.z, a.k, a.f, a.ry].iter().zip(list(b)) {
            assert!((x - y).abs() < 1e-9, "шапка: {x} и {y}");
        }
    }
}
