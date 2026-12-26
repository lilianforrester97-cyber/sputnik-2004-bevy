//! Трава растёт там же, где в браузерной игре. Эталон: tests/golden/lawn.json, снят tools/export/lawn.mjs.
use serde_json::Value;
use sputnik_core::{lawn::Lawn, map::Map};
use std::path::PathBuf;

#[test]
fn lawn_matches() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let (map, lawn) = (Map::load(&assets).unwrap(), Lawn::load(&assets).unwrap());
    let g: Value = serde_json::from_str(include_str!("golden/lawn.json")).unwrap();
    let n = |v: &Value| v.as_f64().unwrap();
    let mut worst: f64 = 0.0;
    let mut plants = 0;
    let mut at = String::new();
    for c in g.as_array().unwrap() {
        let (i, j, dense) = (n(&c["i"]) as i64, n(&c["j"]) as i64, c["dense"].as_bool().unwrap());
        let ours = lawn.cell(&map, i, j, dense);
        assert_eq!(ours.len() as f64, n(&c["n"]), "квадрат {i}, {j}, густой {dense}");
        for (k, q) in c["some"].as_array().unwrap().iter().enumerate() {
            let p = &ours[k * 7];
            assert_eq!(p.card as f64, n(&q[0]), "вид куста {k} в {i}, {j}");
            for (m, (a, b)) in [p.pos[0], p.pos[1], p.pos[2], p.turn[0], p.turn[1], p.size, p.tint].iter().zip(q.as_array().unwrap()[1..].iter()).enumerate() {
                let d = (a - n(b)).abs();
                if d > worst {
                    worst = d;
                    at = format!("квадрат {i}, {j}, густой {dense}, куст {}, число {m}: Rust {a}, игра {b}, место {:?}", k * 7, p.pos);
                }
            }
        }
        plants += ours.len();
    }
    println!("трава: кустов {plants}, наибольшее расхождение {worst:e}, {at}");
    // эталон хранится в числах одинарной точности
    assert!(worst < 3e-4, "{worst}");
}
