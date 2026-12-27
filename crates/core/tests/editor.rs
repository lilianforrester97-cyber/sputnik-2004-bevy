//! Стол редактора: правка, отмена, сохранение и повторный запуск дают одну и ту же карту.
use serde_json::Value;
use sputnik_core::{
    data::Layout,
    editor::{Desk, Found, Ray, Rec, Site, What},
    edits::{Goods, Karta, Tag, World, apply, floor_at},
    fauna::Herd,
    kit::Rand,
    lawn::Bans,
    map::Map,
    models::Models,
};
use std::{fs, path::PathBuf};

struct Base {
    map: Map,
    models: Models,
    about: Value,
    assets: PathBuf,
}
fn base() -> Base {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    Base { map: Map::load(&assets).unwrap(), models: Models::load(&assets).unwrap(), about: serde_json::from_slice(&fs::read(assets.join("world/world.json")).unwrap()).unwrap(), assets }
}
impl Base {
    /// Запуск игры с таким файлом карты.
    fn run(&self, k: &Karta) -> (World, Desk) {
        let mut w = World { layout: Layout::load(&self.assets).unwrap(), about: self.about.clone(), bans: Bans::default(), fixed: Default::default() };
        let laid = apply(&mut Map::load(&self.assets).unwrap(), &self.models, &mut w, k);
        assert_eq!((laid.lost, laid.twice), (0, 0));
        (w, Desk::new(k.clone(), laid))
    }
}
fn first(l: &Layout, id: &str, skip: usize) -> u32 {
    let k = l.kinds.iter().filter(|k| k.id == id).flat_map(|k| k.start..k.start + k.count).nth(skip);
    k.unwrap_or_else(|| panic!("нет {id}")) as u32
}
/// Всё, обо что бьются и что светит, без порядка.
fn stock(g: &Goods) -> Vec<String> {
    let f = |v: f64| (v * 200.0).round() as i64;
    let mut l: Vec<String> = g.all.iter().filter(|t| !t.off).map(|t| format!("{:?} {:?} {:?} {:?} {}", t.tag, t.p.map(f), t.y.map(f), if t.tag == Tag::Pole { 0 } else { f(t.r) }, t.hard)).collect();
    l.sort();
    l
}
/// Сколько строк не совпало: на границе округления их бывает немного.
fn differ(a: &[String], b: &[String]) -> usize {
    a.iter().filter(|s| b.binary_search(s).is_err()).count() + b.iter().filter(|s| a.binary_search(s).is_err()).count()
}

#[test]
fn fifty_steps_and_back() {
    let b = base();
    let (w, mut d) = b.run(&Karta::default());
    let site = Site { map: &b.map, layout: &w.layout, models: &b.models };
    let (all, before) = (stock(&d.goods).len(), stock(&d.goods));
    let mut r = Rand::new("пятьдесят");
    let mut wiped = 0;
    for step in 0..75 {
        let id = *r.pick(&["lamp", "picket", "house_porch", "spruce", "boulder_moss", "ail", "sign_curve", "guardrail"]);
        let i = d.lift(site, first(&w.layout, id, r.i(0, 3) as usize));
        d.pick(vec![i]);
        if d.recs[i].now.del {
            continue;
        }
        match step % 7 {
            0 => {
                d.begin();
                (0..5).for_each(|_| d.carry(site, 0.7, -0.3));
                d.turn(site, 0.4, 1.1);
                d.end();
            }
            1 => _ = d.kill(site),
            2 => _ = d.other(site),
            3 => {
                assert!(d.copy());
                d.follow(site, r.f(-200.0, 200.0), r.f(-600.0, -400.0));
                d.drop(site, true);
                d.follow(site, r.f(-200.0, 200.0), r.f(-600.0, -400.0));
                d.drop(site, false);
            }
            4 => {
                assert!(d.start_model(site, *r.pick(&["birch", "bench", "house_veranda"]), 0.3));
                d.follow(site, r.f(-200.0, 200.0), r.f(-600.0, -400.0));
                if step % 2 == 0 { d.drop(site, false) } else { d.stop() }
            }
            5 => {
                (d.deep, d.brush) = (step % 2 == 0, 30.0);
                for k in 0..6 {
                    d.sweep(site, 1300.0 + k as f64 * 9.0 + step as f64, -480.0);
                }
                wiped += d.lay().unwrap();
            }
            _ => {
                d.around(site);
                d.begin();
                d.turn(site, -0.2, 0.9);
                d.end();
            }
        }
    }
    assert!(wiped > 100, "кисть убрала {wiped}");
    let k = d.karta(Vec::new(), Vec::new());
    assert!(k.items.len() > 20 && k.clear.len() > 10, "{} {}", k.items.len(), k.clear.len());
    let mut n = 0;
    while d.undo(site, true) {
        n += 1;
    }
    let after = stock(&d.goods);
    println!("шагов {n}, записей было {}, принадлежностей {all}, не вернулось {}", k.items.len(), differ(&before, &after));
    assert!(n >= 50);
    // длинный забор остаётся разрезанным на куски, остальное на прежних местах
    let odd = before.iter().filter(|s| after.binary_search(s).is_err()).chain(after.iter().filter(|s| before.binary_search(s).is_err()));
    for l in odd {
        assert!(l.starts_with("Seg") && l.ends_with("false"), "{l}");
    }
    let k = d.karta(Vec::new(), Vec::new());
    assert!(k.clear.is_empty());
    for q in &k.items {
        // место прежнее; вернуть запись целиком браузерная игра тоже не умеет
        let (at, to) = (q.at.expect("добавленных не осталось"), q.to.expect("убранных не осталось"));
        assert!((at[0] - to.x).abs() < 0.011 && (at[1] - to.z).abs() < 0.011, "{q:?}");
    }
}

#[test]
fn saved_and_started_again() {
    let b = base();
    let (w, mut d) = b.run(&Karta::default());
    let site = Site { map: &b.map, layout: &w.layout, models: &b.models };
    // дом с дымом и именем, фонарь, штакетник, дерево
    for (id, n) in [("house_porch", 0), ("lamp", 1), ("picket", 5), ("spruce", 40), ("ail", 0)] {
        let i = d.lift(site, first(&w.layout, id, n));
        d.pick(vec![i]);
        d.begin();
        d.carry(site, 2.0, 1.5);
        d.turn(site, 0.6, 1.2);
        d.end();
    }
    let lamp = d.lift(site, first(&w.layout, "lamp", 1));
    d.pick(vec![lamp]);
    d.copy();
    d.follow(site, -250.0, -180.0);
    d.drop(site, false);
    let gone = d.lift(site, first(&w.layout, "house_porch", 2));
    d.pick(vec![gone]);
    d.kill(site);
    d.brush = 20.0;
    d.sweep(site, 1320.0, -480.0);
    d.lay();
    assert!(!d.saved);
    let k = d.karta(Vec::new(), vec![Herd { id: "goat".into(), n: 2, x: 1.0, z: 2.0, r: 6.0, pen: 0 }]);
    assert!(k.herds.is_none() && k.cars.is_none());
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("karta-test/saved.json");
    k.store(&file).unwrap();
    let k = Karta::load(&file).unwrap();

    let (w2, mut d2) = b.run(&k);
    let live = stock(&d.goods);
    let again = stock(&d2.goods);
    println!("записей {}, принадлежностей {} и {}, отличий {}", k.items.len(), live.len(), again.len(), differ(&live, &again));
    assert!(live.len().abs_diff(again.len()) <= 3 && differ(&live, &again) < 14);
    // второй сеанс поднимает те же записи и не плодит новых
    let site = Site { map: &b.map, layout: &w2.layout, models: &b.models };
    for r in d.recs.iter().filter(|r| r.live() && r.dirty) {
        let ray = Ray { o: [r.now.x, r.y + 400.0, r.now.z], d: [0.0, -1.0, 0.0] };
        let place = (0..w2.layout.len()).find(|i| w2.layout.kind(*i).id == r.id && (w2.layout.place(*i).pos[0] as f64 - r.now.x).abs() < 2e-3 && (w2.layout.place(*i).pos[2] as f64 - r.now.z).abs() < 2e-3).unwrap_or_else(|| panic!("нет {} после запуска", r.id));
        let p = w2.layout.place(place);
        assert!((p.pos[1] as f64 - r.y).abs() < 5e-3 && (p.yaw as f64 - r.now.ry).sin().abs() < 2e-3 && (p.scale[1] as f64 - r.now.s[1]).abs() < 2e-3);
        assert!(ray.ground(&b.map).is_some());
        let i = d2.lift(site, place as u32);
        d2.pick(vec![i]);
        d2.begin();
        d2.carry(site, 0.5, 0.0);
        d2.end();
    }
    let k2 = d2.karta(Vec::new(), Vec::new());
    assert_eq!(k2.items.len(), k.items.len());
    assert_eq!(k2.items.iter().filter(|q| q.at.is_none()).count(), 1);
}

#[test]
fn the_mouse_finds_things() {
    let b = base();
    let (w, mut d) = b.run(&Karta::default());
    let site = Site { map: &b.map, layout: &w.layout, models: &b.models };
    let look = |x: f64, y: f64, z: f64, from: [f64; 3]| {
        let v = [x - from[0], y - from[1], z - from[2]];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        Ray { o: from, d: v.map(|v| v / l) }
    };
    for (id, up) in [("house_porch", 1.5), ("lamp", 2.0), ("spruce", 3.0), ("sign_curve", 1.8), ("picket", 0.6)] {
        let place = first(&w.layout, id, 0);
        let p = w.layout.place(place as usize).pos.map(f64::from);
        // хотя бы с одной из восьми сторон её ничто не загораживает
        let seen = (0..8).any(|k| {
            let (s, c) = (k as f64 * 0.785).sin_cos();
            let from = [p[0] + c * 16.0, floor_at(&b.map, p[0] + c * 16.0, p[2] + s * 16.0) + 6.0, p[2] + s * 16.0];
            let ray = look(p[0], p[1] + up, p[2], from);
            let max = ray.ground(&b.map).map_or(1500.0, |g| g[2] + 1.2);
            d.hit(site, &ray, max).is_some_and(|h| h.0 == Found::Place(place))
        });
        assert!(seen, "{id} не выбирается");
    }
    // передвинутое находится на новом месте, удалённое не находится
    let place = first(&w.layout, "house_porch", 0);
    let i = d.lift(site, place);
    d.pick(vec![i]);
    d.begin();
    d.carry(site, 0.0, 400.0);
    d.set(site, i, |o| o.dy = 60.0);
    d.end();
    let r = &d.recs[i];
    let ray = look(r.now.x, r.y + 1.5, r.now.z, [r.now.x + 20.0, r.y + 4.0, r.now.z + 3.0]);
    assert_eq!(d.hit(site, &ray, 100.0).map(|h| h.0), Some(Found::Rec(i)));
    assert_eq!(d.lines(site, None).len(), 12);
    d.kill(site);
    assert_eq!(d.hit(site, &ray, 100.0), None);
    assert!(d.undo(site, true) && d.hit(site, &ray, 100.0).is_some());

    // машина коробкой, зверь шаром
    let car = Rec::car(Some(1), "niva", "Нива", [0.0, 0.0, 0.0], 0.5, [3.7, 1.6, 1.7], None, None);
    let ray = look(0.0, 0.8, 0.0, [10.0, 3.0, 4.0]);
    assert!(ray.block([0.0; 3], 0.5, &car.body, 1e3).is_some_and(|t| t > 8.0 && t < 11.0) && ray.block([0.0, 4.0, 0.0], 0.5, &car.body, 1e3).is_none());
    assert!(ray.ball([0.0, 0.8, 0.0], 0.5).is_some() && ray.ball([0.0, 3.8, 0.0], 0.5).is_none());
    let i = d.guest(car.clone());
    assert_eq!(d.guest(car), i);
    d.pick(vec![i]);
    d.begin();
    d.carry(site, 1.0, 1.0);
    d.end();
    assert_eq!(d.recs[i].what, What::Car);
    assert!(d.karta(Vec::new(), Vec::new()).cars.is_some());
}

/// «Другой вариант» и «Вид модели» перебирают только готовое.
#[test]
fn ready_variants_only() {
    let b = base();
    let (w, mut d) = b.run(&Karta::default());
    let site = Site { map: &b.map, layout: &w.layout, models: &b.models };
    for k in w.layout.kinds.iter().filter(|k| k.cls != "animal") {
        let mut look = sputnik_core::edits::Look::new(k.seed, &k.over);
        for _ in 0..15 {
            let Some(l) = b.models.next(&k.id, &look, &k.cls) else { break };
            assert!(b.models.find(&k.id, &l).is_some_and(|m| m.cls == k.cls), "{} {l:?}", k.id);
            look = l;
        }
        for (key, all) in b.models.choices(&k.id, &k.cls) {
            assert!(all.len() > 1);
            for v in all {
                let l = b.models.choose(&k.id, &look, &k.cls, &key, &v).unwrap_or_else(|| panic!("{} {key} {v}", k.id));
                assert!(b.models.find(&k.id, &l).is_some());
            }
        }
    }
    let i = d.lift(site, first(&w.layout, "sign_curve", 0));
    d.pick(vec![i]);
    let was = d.recs[i].now.look.clone();
    let (key, all) = b.models.choices("sign_curve", "prop").remove(0);
    let other = all.iter().find(|v| Some(*v) != was.over.get(&key)).unwrap().clone();
    d.choose(site, &key, &other);
    assert_eq!(d.recs[i].now.look.over.get(&key).unwrap_or(&Value::Null), &other);
    let k = d.karta(Vec::new(), Vec::new());
    assert_eq!(k.items[0].look.as_ref(), Some(&d.recs[i].now.look));
}
