//! Сверка карты с браузерной версией: 21 дорога и 1540 точек.
use serde_json::Value;
use sputnik_core::map::Map;
use std::path::PathBuf;

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Самое большое расхождение и где оно.
#[derive(Default)]
struct Worst(f64, String);
impl Worst {
    fn see(&mut self, ours: f64, game: f64, at: impl Fn() -> String) {
        let d = (ours - game).abs();
        if d > self.0 || d.is_nan() {
            *self = Worst(d, format!("{}: Rust {ours}, игра {game}", at()));
        }
    }
    #[track_caller]
    fn within(&self, eps: f64, what: &str) {
        println!("{what}: наибольшее расхождение {:e} {}", self.0, self.1);
        assert!(self.0 <= eps, "{what}: {:e} больше {eps:e}, {}", self.0, self.1);
    }
}

#[test]
fn map_matches() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets = here.join("../../assets");
    if !assets.join("world/leaves.bin").exists() {
        eprintln!("assets не выгружены, проверка пропущена");
        return;
    }
    let g: Value = serde_json::from_slice(&std::fs::read(here.join("tests/golden/map.json")).unwrap()).unwrap();
    let t = std::time::Instant::now();
    let m = Map::load(&assets).unwrap();
    println!("карта построена за {:?}", t.elapsed());

    let mut base = Worst::default();
    for p in g["base"].as_array().unwrap() {
        let (x, z) = (n(&p[0]), n(&p[1]));
        base.see(m.base(x, z), n(&p[2]), || format!("base {x} {z}"));
        base.see(m.base_at(x, z), n(&p[3]), || format!("base_at {x} {z}"));
    }
    base.within(1e-6, "рельеф");

    let mut line = Worst::default();
    for (r, q) in m.roads.iter().zip(g["roads"].as_array().unwrap()) {
        assert_eq!(r.id, q["id"].as_str().unwrap());
        assert_eq!(r.n as f64, n(&q["n"]), "отсчётов у {}", r.id);
        assert_eq!(r.bridges.len(), q["bridges"].as_array().unwrap().len(), "мостов у {}", r.id);
        line.see(r.len, n(&q["len"]), || format!("длина {}", r.id));
        for s in q["samples"].as_array().unwrap() {
            let i = n(&s[0]) as usize;
            for (k, v) in [r.x[i], r.y[i], r.z[i], r.tx[i], r.tz[i], r.kap[i], r.bank[i], r.br[i] as f32].into_iter().enumerate() {
                line.see(v as f64, n(&s[k + 1]), || format!("{} отсчёт {i} поле {k}", r.id));
            }
        }
    }
    line.within(1e-4, "дороги");

    let (mut ground, mut mesh) = (Worst::default(), Worst::default());
    for p in g["ground"].as_array().unwrap() {
        let (x, z) = (n(&p[0]), n(&p[1]));
        ground.see(m.ground(x, z), n(&p[2]), || format!("{x} {z}"));
        mesh.see(m.mesh(x, z), n(&p[3]), || format!("{x} {z}"));
    }
    ground.within(1e-3, "земля");
    mesh.within(1e-3, "сетка");

    let mut wheel = Worst::default();
    for p in g["drive"].as_array().unwrap() {
        let (x, z) = (n(&p[0]), n(&p[1]));
        let o = m.drive(x, z);
        wheel.see(o.h, n(&p[2]), || format!("высота {x} {z}"));
        assert_eq!(format!("{:?}", o.surface).to_lowercase(), p[3].as_str().unwrap(), "покрытие {x} {z}");
        assert_eq!(o.road.map(|r| m.roads[r].id.as_str()), p[6].as_str(), "дорога {x} {z}");
        if n(&p[4]) < 1e8 {
            wheel.see(o.d, n(&p[4]), || format!("поперёк {x} {z}"));
            wheel.see(o.s, n(&p[5]), || format!("вдоль {x} {z}"));
        }
    }
    wheel.within(1e-3, "под колесом");
}
