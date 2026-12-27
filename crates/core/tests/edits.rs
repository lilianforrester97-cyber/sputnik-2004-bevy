//! Правки карты: круг чтение-запись, совпадение с applyEdits() браузерной игры. Эталон снят tools/export/edits.mjs.
use serde_json::Value;
use sputnik_core::{
    data::{Kind, Layout, Place},
    edits::{Edit, Goods, Karta, Look, Shape, Spot, Tag, World, apply, cm, guess, light, lods},
    lawn::Bans,
    map::Map,
    models::Models,
    vehicle::Colliders,
};
use std::{collections::BTreeMap, fs, path::PathBuf};

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}
fn golden() -> Value {
    serde_json::from_slice(&fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/edits.json")).unwrap()).unwrap()
}
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}
fn nums(v: &Value) -> Vec<f64> {
    list(v).iter().map(|v| v.as_f64().unwrap()).collect()
}

fn world(v: &Value) -> World {
    let kinds = list(&v["types"]).iter().map(|t| {
        let cls = t["cls"].as_str().unwrap();
        let k = Kind { file: t["file"].as_str().unwrap().into(), id: t["id"].as_str().unwrap().into(), seed: t["seed"].as_u64().unwrap() as u32, over: t["over"].clone(), cls: cls.into(), lod: lods(cls), start: 0, count: 0 };
        let places = list(&t["list"]).iter().map(|o| {
            let f: Vec<f32> = nums(o).into_iter().map(|v| v as f32).collect();
            Place { pos: [f[0], f[1], f[2]], yaw: f[3], scale: [f[4], f[5], f[6]], pitch: f[7], tint: f[8] }
        });
        (k, places.collect())
    });
    let keep = list(&v["keep"]).iter().map(|k| nums(k).try_into().unwrap()).collect();
    World { layout: Layout::pack(kinds.collect()), about: v["about"].clone(), bans: Bans { keep, floors: list(&v["floors"]).iter().map(nums).collect() }, fixed: Default::default() }
}

/// Два списка чисел совпадают как множества: порядок у нас свой.
fn same(what: &str, ours: Vec<Vec<f64>>, game: Vec<Vec<f64>>) -> f64 {
    let key = |v: &Vec<f64>| v.iter().map(|x| (x * 50.0).round() as i64).collect::<Vec<_>>();
    if ours.len() != game.len() {
        let far = |a: &Vec<f64>, l: &[Vec<f64>]| l.iter().map(|b| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)).fold(f64::INFINITY, f64::min) > 2e-3;
        let odd = |a: &[Vec<f64>], b: &[Vec<f64>]| a.iter().filter(|q| far(q, b)).cloned().collect::<Vec<_>>();
        panic!("{what}: у нас {}, в игре {}; лишние {:?}, не хватает {:?}", ours.len(), game.len(), odd(&ours, &game), odd(&game, &ours));
    }
    let mut left = game;
    let mut worst = 0.0f64;
    for o in &ours {
        let far = |g: &Vec<f64>| if g.len() == o.len() { g.iter().zip(o).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) } else { f64::INFINITY };
        let (i, d) = left.iter().enumerate().map(|(i, g)| (i, far(g))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(d < 2e-3, "{what}: у нас {o:?}, в игре ближе всего {:?} ({:?})", left[i], key(&left[i]));
        worst = worst.max(d);
        left.swap_remove(i);
    }
    worst
}

fn n(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}
fn things(about: &Value, path: &str) -> Vec<Vec<f64>> {
    let one = |v: &Value| match path {
        _ if v.is_null() => vec![1e9],
        "/circles" => vec![n(v, "x"), n(v, "z"), n(v, "r"), n(v, "y"), f64::from(u8::from(v["hard"] == true))],
        "/segs" => [nums(&v["a"]), nums(&v["b"]), vec![f64::from(u8::from(v["hard"] == true)), f64::from(u8::from(v.get("rail").is_some_and(|r| !r.is_null())))]].concat(),
        "/places" if v.get("a").is_some() => vec![n(&v["a"], "x"), n(&v["a"], "z"), n(&v["a"], "tx"), n(&v["a"], "tz"), n(v, "y")],
        "/places" => vec![n(v, "x"), n(v, "z")],
        "/poles" => vec![n(v, "x"), n(v, "y"), n(v, "z"), n(v, "ry")],
        _ => vec![n(v, "x"), n(v, "y"), n(v, "z"), v["k"].as_f64().unwrap_or(1.0)],
    };
    list(about.pointer(path).unwrap()).iter().map(one).collect()
}

#[test]
fn same_as_the_game() {
    let (models, g) = (Models::load(&assets()).unwrap(), golden());
    for case in list(&g["cases"]) {
        let mut map = Map::load(&assets()).unwrap();
        let name = case["name"].as_str().unwrap();
        let (karta, bad) = Karta::parse(case["edits"].to_string().as_bytes()).unwrap();
        assert_eq!(bad, 0);
        let mut w = world(&case["before"]);
        let laid = apply(&mut map, &models, &mut w, &karta);
        assert_eq!((laid.found as u64, laid.lost as u64, laid.twice), (case["res"]["found"].as_u64().unwrap(), case["res"]["lost"].as_u64().unwrap(), 0), "{name}");
        let after = world(&case["after"]);
        let places = |l: &Layout| {
            let mut m: BTreeMap<String, Vec<Vec<f64>>> = BTreeMap::new();
            for k in &l.kinds {
                let one = |p: Place| [&p.pos[..], &[p.yaw.sin(), p.yaw.cos()], &p.scale, &[p.pitch, p.tint]].concat().into_iter().map(f64::from).collect();
                m.entry(k.file.clone()).or_default().extend(l.places(k).map(one));
            }
            m
        };
        let (ours, game) = (places(&w.layout), places(&after.layout));
        assert_eq!(ours.keys().collect::<Vec<_>>(), game.keys().collect::<Vec<_>>(), "{name}: виды");
        let mut worst = 0.0f64;
        for ((file, a), (_, b)) in ours.into_iter().zip(game) {
            worst = worst.max(same(&format!("{name}, {file}"), a, b));
        }
        for path in ["/circles", "/segs", "/lamps", "/smokes", "/fauna/extra/fires", "/places", "/poles"] {
            worst = worst.max(same(&format!("{name}, {path}"), things(&w.about, path), things(&after.about, path)));
        }
        let keep = |b: &Bans| b.keep.iter().map(|k| k.to_vec()).collect();
        worst = worst.max(same(&format!("{name}, трава"), keep(&w.bans), keep(&after.bans)));
        worst = worst.max(same(&format!("{name}, полы"), w.bans.floors.clone(), after.bans.floors.clone()));
        assert_eq!(w.about["fauna"]["herds"].as_array().map(Vec::len), after.about["fauna"]["herds"].as_array().map(Vec::len));
        println!("{name}: найдено {}, пропало {}, худшее расхождение {worst:.1e}", laid.found, laid.lost);

        // номера вещей и записей указывают куда надо, номера препятствий идут подряд
        for (place, item) in &laid.from {
            let q = &karta.items[*item];
            assert_eq!(w.layout.kind(*place as usize).id, q.id);
            assert!((w.layout.place(*place as usize).pos[0] as f64 - q.to.unwrap().x).abs() < 1e-3);
        }
        let col = Colliders::read(&w.about);
        for (id, i) in laid.goods.solids().enumerate() {
            let t = laid.goods.all[i];
            assert!(col.at(t.p[0], t.p[1]).count() > 0, "нет препятствия {id}");
        }
    }
}

/// Коробки грубой ступени в GLB те же, что строит игра; форма новой модели тоже.
#[test]
fn bounds_and_guess() {
    let models = Models::load(&assets()).unwrap();
    let (mut worst, mut count) = ((0.0f64, String::new()), 0);
    for s in list(&golden()["shapes"]) {
        let (file, cls) = (s[0].as_str().unwrap(), s[1].as_str().unwrap());
        let m = models.by_file(file).unwrap_or_else(|| panic!("нет {file}"));
        assert_eq!(m.cls, cls, "{file}");
        // у деревьев и мелочи коробка ни на что не влияет
        if light(cls) {
            continue;
        }
        let b = models.low(m).unwrap();
        for (a, g) in b.lo.iter().chain(&b.hi).zip(nums(&s[2]).iter().chain(&nums(&s[3]))) {
            if (a - g).abs() > worst.0 {
                worst = ((a - g).abs(), file.into());
            }
        }
        let game: Vec<Vec<f64>> = list(&s[4]).iter().map(|q| nums(&Value::from(list(q)[1..].to_vec()))).collect();
        let ours: Vec<Vec<f64>> = guess(&m.id, cls, &b)
            .into_iter()
            .map(|q| match q {
                Shape::Circle { at, r, hard } => vec![at[0], at[1], r, f64::from(u8::from(hard))],
                Shape::Line { a, b, hard } => vec![a[0], a[1], b[0], b[1], f64::from(u8::from(hard))],
                Shape::Light { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(ours.len(), game.len(), "{file}");
        for (a, b) in ours.iter().zip(&game) {
            assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.0101), "{file}: у нас {a:?}, в игре {b:?}");
        }
        count += 1;
    }
    println!("моделей {count}, худшая коробка {worst:?}");
    assert!(worst.0 < 1e-3, "{worst:?}");
}

fn sample() -> Karta {
    let spot = Spot { x: -212.09, z: 622.22, dy: -0.15, ry: -0.07, s: [1.0; 3], pitch: 0.0 };
    Karta {
        items: vec![
            Edit { id: "sign_chevron".into(), at: Some([-206.54, 622.19]), to: Some(spot), look: Some(Look::new(4, &serde_json::json!({ "dir": "налево", "count": "две" }))), ..Edit::default() },
            Edit { id: "overlook".into(), at: Some([255.32, 803.39]), ..Edit::default() },
            Edit { id: "lamp".into(), to: Some(Spot { s: [1.0, -0.5, 1.2], pitch: 0.1, ..spot }), look: Some(Look::new(6, &Value::Null)), cls: Some("prop".into()), pad: Some(true), col: Some(vec![Shape::Circle { at: [0.0, 0.0], r: 0.2, hard: true }, Shape::Light { tag: Tag::Lamp, at: [1.5, 5.95, 0.0], k: 1.0 }]), ..Edit::default() },
        ],
        clear: vec![[10.5, -20.0, 12.0, 1.0]],
        cars: None,
        herds: Some(Vec::new()),
    }
}

#[test]
fn there_and_back() {
    let f = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("karta-test/karta.json");
    let k = sample();
    k.store(&f).unwrap();
    let new = Karta::load(&f).unwrap();
    assert_eq!((&new.items, &new.clear, new.cars.is_none(), new.herds.as_ref().map(Vec::len)), (&k.items, &k.clear, true, Some(0)));
    assert_eq!(new.text(), k.text());
    // целые числа как у браузера, без «.0»
    let text = fs::read_to_string(&f).unwrap();
    assert!(text.contains(r#""to":[-212.09,622.22,-0.15,-0.07,1,0]"#), "{text}");
    assert!(text.contains(r#""col":[["c",0,0,0.2,1],["l",1.5,5.95,0,1]]"#), "{text}");

    // испорченный файл откладывается, а не затирается
    fs::write(&f, "{ не то").unwrap();
    assert!(Karta::load(&f).is_err());
    assert!(!f.exists() && f.with_extension("bad.json").exists());
    assert!(Karta::load(&f).unwrap().is_empty());
}

/// Файл владельца: прочитан целиком, записан теми же значениями. Лежит в архиве исходников, без него проверка пропускается.
#[test]
fn owners_file() {
    let Ok(text) = fs::read(std::env::var("KARTA").unwrap_or_default()) else { return println!("нет файла владельца: KARTA=путь") };
    let (k, bad) = Karta::parse(&text).unwrap();
    assert_eq!((bad, k.items.len()), (0, 434));
    let (old, new): (Value, Value) = (serde_json::from_slice(&text).unwrap(), serde_json::from_str(&k.text()).unwrap());
    let mut odd = 0;
    for (a, b) in list(&old["items"]).iter().zip(list(&new["items"])) {
        if a != b {
            odd += 1;
            println!("было {a}\nстало {b}");
        }
    }
    assert_eq!(odd, 0);
    assert_eq!((&old["cars"], &old["herds"], &old["clear"]), (&new["cars"], &new["herds"], &new["clear"]));

    // правки владельца уже запечены: тот же файл поверх карты ничего не добавляет второй раз
    let a = assets();
    let layout = Layout::load(&a).unwrap();
    let about: Value = serde_json::from_slice(&fs::read(a.join("world/world.json")).unwrap()).unwrap();
    let before = (layout.len(), Goods::read(&about).solids().count());
    let mut w = World { layout, about, bans: Bans::default(), fixed: Default::default() };
    let laid = apply(&mut Map::load(&a).unwrap(), &Models::load(&a).unwrap(), &mut w, &k);
    println!("поверх запечённых: найдено {}, пропало {}, уже стоят {}, предметов было {} стало {}", laid.found, laid.lost, laid.twice, before.0, w.layout.len());
    assert_eq!(laid.twice, k.items.iter().filter(|q| q.at.is_none()).count());
    assert_eq!((w.layout.len(), laid.goods.solids().count()), before);
}

/// Каждая модель карты находится по своему месту, даже если она стоит ровно между сантиметрами.
#[test]
fn every_place_is_found() {
    let a = assets();
    let (mut map, models) = (Map::load(&a).unwrap(), Models::load(&a).unwrap());
    let mut w = World { layout: Layout::load(&a).unwrap(), about: serde_json::json!({}), bans: Bans::default(), fixed: Default::default() };
    let (n, mut items, mut close) = (w.layout.len(), Vec::new(), 0);
    for i in 0..n {
        let p = w.layout.place(i).pos.map(f64::from);
        let edge = |v: f64| ((v * 100.0).abs().fract() - 0.5).abs() < 0.03;
        if edge(p[0]) || edge(p[2]) {
            close += 1;
            // и так, как округлил бы браузер, и как мы
            let at = if close % 2 == 0 { [cm(p[0], p[2]).0 as f64 / 100.0, cm(p[0], p[2]).1 as f64 / 100.0] } else { [(p[0] * 100.0 + 0.5).floor() / 100.0, (p[2] * 100.0 + 0.5).floor() / 100.0] };
            items.push(Edit { id: w.layout.kind(i).id.clone(), at: Some(at), ..Edit::default() });
        }
    }
    let laid = apply(&mut map, &models, &mut w, &Karta { items, ..Karta::default() });
    println!("у границы сантиметра {close}, нашлось {}, пропало {}", laid.found, laid.lost);
    assert_eq!((laid.found, laid.lost, w.layout.len()), (close, 0, n - close));
}

/// Провода деревни: число точек, выборка и сумма из buildWires() браузерной игры на той же карте.
#[test]
fn village_wires() {
    let about: Value = serde_json::from_slice(&fs::read(assets().join("world/world.json")).unwrap()).unwrap();
    let ours = Goods::read(&about).wires();
    assert_eq!(ours.len(), 6768);
    for (i, p) in [(0, [-1727.3247f32, 38.6193, 193.6406]), (25, [-1729.946, 38.8793, 191.594]), (1000, [-1484.0879, 30.4859, -160.9281]), (6767, [-554.4653, 108.5171, -825.7164])] {
        assert!(ours[i].iter().zip(p).all(|(a, b)| (a - b).abs() < 3e-4), "{i}: {:?}, в игре {p:?}", ours[i]);
    }
    let sum: f64 = ours.iter().flatten().map(|v| f64::from(*v)).sum();
    assert!((sum + 5_055_600.06).abs() < 1.0, "сумма {sum}");
}
