//! Сверка физики: 22 заезда с одинаковым вводом, состояние каждые 0,25 с.
use serde_json::Value;
use sputnik_core::{
    map::Map,
    vehicle::{Car, Colliders, Flat, Input, Passport, Road, Weather},
};
use std::path::PathBuf;

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Тот же ввод, что в tools/export/golden.mjs.
fn input(t: f64) -> Input {
    Input { throttle: if t < 9.0 { 0.8 } else if t < 12.0 { 0.0 } else { 0.5 }, brake: if (9.0..11.0).contains(&t) { 0.9 } else { 0.0 }, steer: 0.35 * (t * 0.9).sin(), hand: t > 15.0 && t < 15.6 }
}

/// Наибольшее расхождение по месту, метры, и на каком кадре.
fn drive(c: &mut Car, run: &Value, road: &impl Road, col: &Colliders) -> (f64, usize) {
    let env = Weather { wet: n(&run["env"]["wet"]), snow: n(&run["env"]["snowCover"]) };
    let rows = run["rows"].as_array().unwrap();
    let (dt, mut worst) = (1.0 / 60.0, (0.0, 0));
    for i in 0..n(&run["seconds"]) as usize * 60 {
        if i % 15 == 0 {
            let g = &rows[i / 15];
            assert_eq!(n(&g[0]) as usize, i);
            let ours = [c.p.x, c.p.y, c.p.z, c.q.x, c.q.y, c.q.z, c.q.w, c.v.x, c.v.y, c.v.z, c.w.x, c.w.y, c.w.z, c.rpm / 1000.0, c.gear as f64, c.steer, c.slip];
            for (k, v) in ours.into_iter().enumerate() {
                let q = n(&g[k + 1]) / if k == 13 { 1000.0 } else { 1.0 };
                let d = (v - q).abs();
                if !(d <= worst.0) {
                    worst = (d, i);
                }
            }
            if let Some(t) = &c.tow {
                for (k, v) in t.p.arr().into_iter().enumerate() {
                    let d = (v - n(&g[k + 18])).abs();
                    if !(d <= worst.0) {
                        worst = (d, i);
                    }
                }
            }
        }
        c.update(dt, input(i as f64 * dt), env, road, col);
    }
    worst
}

#[test]
fn physics_matches() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets = here.join("../../assets");
    if !assets.join("vehicles/passports.json").exists() {
        eprintln!("assets не выгружены, проверка пропущена");
        return;
    }
    let g: Value = serde_json::from_slice(&std::fs::read(here.join("tests/golden/cars.json")).unwrap()).unwrap();
    let (map, col, all, none) = (Map::load(&assets).unwrap(), Colliders::load(&assets).unwrap(), Passport::load_all(&assets).unwrap(), Colliders::default());
    let mut bad = Vec::new();
    for run in g["runs"].as_array().unwrap() {
        let id = run["id"].as_str().unwrap();
        let mut c = Car::new(all[id].clone());
        let start = run["on"].as_f64();
        match start {
            Some(s) => c.place(&map, 0, s, 1.78, 1.0),
            None => c.stand(0.0, 0.0, 0.0, 0.0),
        }
        if let Some(t) = run["tow"].as_str() {
            c.tow = Some(Box::new(Car::new(all[t].clone())));
            c.pull();
        }
        let t = std::time::Instant::now();
        let (d, at) = if start.is_some() { drive(&mut c, run, &map, &col) } else { drive(&mut c, run, &Flat, &none) };
        println!("{id:16} {:>6} {} расхождение {d:.1e} на {:.1} с, посчитано за {:?}", run["on"].to_string(), if c.tow.is_some() { "с прицепом" } else { "" }, at as f64 / 60.0, t.elapsed());
        if !(d < 1e-3) {
            bad.push(format!("{id} {}: {d:e} на кадре {at}", run["on"]));
        }
    }
    assert!(bad.is_empty(), "не сошлись:\n{}", bad.join("\n"));
}
