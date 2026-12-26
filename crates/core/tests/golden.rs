//! Сверка с браузерной версией. Эталон пересоздаётся командой `node tools/export/golden.mjs`.
use serde_json::Value;
use sputnik_core::{data::Layout, kit, land};
use std::path::PathBuf;

fn golden(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    serde_json::from_slice(&std::fs::read(p).expect("нет эталона")).unwrap()
}
fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
#[track_caller]
fn near(a: f64, b: f64, eps: f64, what: &str) {
    assert!((a - b).abs() <= eps, "{what}: Rust {a}, игра {b}, разница {:e}", (a - b).abs());
}

#[test]
fn random_is_bit_exact() {
    for r in golden("math.json")["rand"].as_array().unwrap() {
        let key = r["key"].as_str().unwrap();
        let mut q = kit::Rand::new(key);
        assert_eq!(q.state as f64, n(&r["seed"]), "зерно {key}");
        let mut s = q.sub("ветки");
        for v in r["next"].as_array().unwrap() {
            assert_eq!(q.next(), n(v), "ряд {key}");
        }
        for v in r["sub"].as_array().unwrap() {
            assert_eq!(s.next(), n(v), "ветка {key}");
        }
    }
}

#[test]
fn noise_is_exact() {
    let g = golden("math.json");
    for p in g["noise"].as_array().unwrap() {
        assert_eq!(kit::noise(n(&p[0]), n(&p[1]), n(&p[2]), n(&p[3]) as i32), n(&p[4]), "шум {p}");
    }
    for p in g["fbm"].as_array().unwrap() {
        assert_eq!(kit::fbm(n(&p[0]) / 40.0, n(&p[1]) / 40.0, n(&p[2]) / 40.0, n(&p[3]) as i32, 4), n(&p[4]), "fbm {p}");
    }
    for p in g["smooth"].as_array().unwrap() {
        assert_eq!(kit::smooth(0.0, 1.0, n(&p[0])), n(&p[1]));
        assert_eq!(kit::smooth(1.0, 0.0, n(&p[0])), n(&p[2]));
    }
}

#[test]
fn water_matches() {
    for p in golden("map.json")["water"].as_array().unwrap() {
        let (x, z) = (n(&p[0]), n(&p[1]));
        near(land::river_d(x, z), n(&p[2]), 1e-9, "до реки");
        near(land::river_w(x), n(&p[3]), 1e-9, "ширина реки");
        near(land::water_y(x), n(&p[4]), 1e-9, "уровень воды");
        near(land::lake_d(x, z), n(&p[5]), 1e-9, "до озера");
        near(land::shore(x, z), n(&p[6]), 1e-9, "до берега");
    }
}

#[test]
fn layout_opens_and_every_model_exists() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    if !assets.join("world/layout.json").exists() {
        eprintln!("assets не выгружены, проверка пропущена");
        return;
    }
    let l = Layout::load(&assets).unwrap();
    let mut seen = 0;
    for k in &l.kinds {
        assert!(assets.join("models").join(&k.file).exists(), "нет модели {}", k.file);
        for p in l.places(k) {
            assert!(p.pos.iter().chain(&p.scale).all(|v| v.is_finite()) && p.pos[0].abs() < 4100.0 && p.pos[2].abs() < 4100.0, "{} стоит в {:?}", k.id, p.pos);
            seen += 1;
        }
    }
    assert_eq!(seen, l.len());
}
