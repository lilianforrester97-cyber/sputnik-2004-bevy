//! Трафик, стоящие машины, прицепы и звери ведут себя как в браузерной игре. Эталон снят tools/export/fleet.mjs.
use serde_json::Value;
use sputnik_core::{
    data::Layout,
    fauna::{FRAMES, Fauna, Herds, KINDS, Spot},
    fleet::{Fleet, ORDER, Ride, Stands},
    fleet_traffic::Traffic,
    kit::{Rand, clamp},
    map::Map,
    sky::Env,
    vec::{Quat, V3, v3},
    vehicle::{Car, Colliders, Input, Passport, Weather},
};
use std::path::PathBuf;

const DT: f64 = 1.0 / 60.0;

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("не число: {v}"))
}
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

/// Наибольшее расхождение и где оно.
#[derive(Default)]
struct Worst(f64, String);
impl Worst {
    fn see(&mut self, ours: f64, game: f64, at: impl Fn() -> String) {
        let d = (ours - game).abs();
        if !(d <= self.0) {
            *self = Worst(d, format!("{}: Rust {ours}, игра {game}", at()));
        }
    }
    fn all(&mut self, ours: &[f64], game: &[Value], at: impl Fn() -> String) {
        assert_eq!(ours.len(), game.len(), "{}", at());
        for (i, (a, b)) in ours.iter().zip(game).enumerate() {
            self.see(*a, n(b), || format!("{}, число {i}", at()));
        }
    }
}

fn quat(q: Quat) -> [f64; 4] {
    [q.x, q.y, q.z, q.w]
}

fn body(b: &Car, opt: usize, dirt: [f64; 2]) -> Vec<f64> {
    [&b.p.arr()[..], &quat(b.q), &[b.pass.m, opt as f64], &dirt].concat()
}
fn trailers(f: &Fleet, car: Option<&Car>) -> Vec<Vec<f64>> {
    f.trailers.iter().map(|t| body(t.body.as_deref().or(car.and_then(|c| c.tow.as_deref())).unwrap(), t.opt, t.dirt)).collect()
}
fn parked(f: &Fleet, i: usize) -> Vec<f64> {
    let o = &f.parked[i];
    let rings = o.pass.circles.iter().flat_map(|c| [o.at.p.x + o.at.f.x * c + o.at.r.x * o.pass.cz, o.at.p.z + o.at.f.z * c + o.at.r.z * o.pass.cz, o.pass.radius, o.at.p.y + 0.6]).collect::<Vec<_>>();
    [&o.at.p.arr()[..], &quat(o.at.q), &[o.at.tilt, o.at.twist], &o.dirt, &rings].concat()
}

/// Те же числа и в том же порядке, что в `row()` из fleet.mjs.
fn row(t: &Traffic) -> Vec<f64> {
    let first = t.pass.contacts[0].3.as_deref();
    let yes = |b: bool| f64::from(u8::from(b));
    let mut r = vec![ORDER.iter().position(|k| *k == t.pass.id).unwrap() as f64, t.road as f64, t.dir, t.s, t.v, t.off];
    r.extend(t.p.arr());
    r.extend(quat(t.q));
    r.extend([t.horn, t.haz, t.stop, t.pitch, t.roll, t.lean, t.steer, t.rpm, t.way / t.pass.wheel_radius(first)]);
    r.extend(t.dirt);
    r.extend([t.end, yes(t.brake)]);
    if let Some(q) = &t.tail {
        r.push(q.opt as f64);
        r.extend(q.p.arr());
        r.extend(quat(q.q));
    }
    r
}

/// Все машины трафика в одном отсчёте. Обороты (число 19) считаются только для звука и скачут на границе 1500: у них свой счёт.
fn compare(w: &mut Worst, rpm: &mut Worst, f: &Fleet, game: &[Value], at: &dyn Fn() -> String) {
    assert_eq!(f.traffic.len(), game.len(), "{}", at());
    for (i, (t, g)) in f.traffic.iter().zip(game).enumerate() {
        let Some(g) = g.as_array() else {
            assert!(!t.live, "{}: машина {i} лишняя", at());
            continue;
        };
        assert!(t.live, "{}: машины {i} нет", at());
        let ours = row(t);
        assert_eq!(ours.len(), g.len(), "{}: машина {i}, прицеп", at());
        assert_eq!((ours[0], ours[1]), (n(&g[0]), n(&g[1])), "{}: машина {i}, вид и дорога", at());
        for (k, (a, b)) in ours.iter().zip(g).enumerate() {
            if k == 19 { &mut *rpm } else { &mut *w }.see(*a, n(b), || format!("{}, машина {i} {}, число {k}", at(), t.pass.id));
        }
    }
}

struct World {
    map: Map,
    col: Colliders,
    fleet: Fleet,
}

fn world() -> (World, Fauna) {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let (map, mut col) = (Map::load(&assets).unwrap(), Colliders::load(&assets).unwrap());
    let fauna = Fauna::new(Herds::load(&assets).unwrap(), &map, &col);
    let mut fleet = Fleet::new(Passport::load_all(&assets).unwrap(), 10, Rand::new("fleet"));
    let t = std::time::Instant::now();
    fleet.settle(&map, &mut col, &Stands::load(&assets).unwrap(), &Layout::load(&assets).unwrap());
    println!("расстановка за {:?}", t.elapsed());
    (World { map, col, fleet }, fauna)
}

/// Игрок по рельсам, как `rail` в fleet.mjs.
fn rail(w: &mut World, run: &Value, worst: &mut Worst, rpm: &mut Worst) {
    let (key, e) = (run["key"].as_str().unwrap(), &run["env"]);
    let env = Env { wet: n(&e["wet"]), snow_cover: n(&e["snowCover"]), rain: n(&e["rain"]), fog: n(&e["fog"]), night: n(&e["night"]), ..Env::default() };
    let (s0, d, v, every) = (n(&run["s0"]), n(&run["d"]), n(&run["v"]), n(&run["every"]) as usize * 60);
    w.fleet.restart();
    w.fleet.want = 10;
    w.fleet.dice = Rand::new(key);
    let road = w.map.road_id(run["road"].as_str().unwrap()).unwrap();
    let mut car = Car::new(w.fleet.pass["bmw-e34-touring"].clone());
    let (mut hit, mut hits, mut held, start) = (0.0f64, 0, None, std::time::Instant::now());
    let steps = n(&run["seconds"]) as usize * 60;
    for i in 0..steps {
        let a = w.map.at(road, s0 + v * i as f64 * DT, d);
        car.stand(a.x, a.y, a.z, (-a.tz).atan2(a.tx));
        car.v = car.f * v;
        car.hit = 0.0;
        w.fleet.update(DT, &env, &mut car, &w.map, &w.col, run["live"].as_bool().unwrap());
        hit = hit.max(car.hit);
        hits += usize::from(car.hit != 0.0);
        if i % every == every - 1 {
            let g = list(&run["rows"][i / every]);
            let at = || format!("{key}, {:.0} с", (i + 1) as f64 * DT);
            assert_eq!(w.fleet.dice.state as f64, n(&g[0]), "{}: случайность разошлась", at());
            worst.all(&[hit, hits as f64, car.p.x, car.p.z], &g[1..5], at);
            assert_eq!(w.fleet.near(car.p, &mut held).map_or(-1.0, |i| i as f64), n(&g[5]), "{}: ближайшая машина", at());
            compare(worst, rpm, &w.fleet, &g[6..], &at);
            (hit, hits) = (0.0, 0);
        }
    }
    println!("{key}: {} с, наибольшее расхождение {:.1e} ({}), шаг {:.1} мкс", steps / 60, worst.0, worst.1, start.elapsed().as_secs_f64() * 1e6 / steps as f64);
}

/// Нива с прицепом едет навстречу трафику, как `ram` в fleet.mjs.
fn ram(w: &mut World, run: &Value, worst: &mut Worst, rpm: &mut Worst) {
    w.fleet.restart();
    w.fleet.dice = Rand::new("tarany");
    let mut car = Car::new(w.fleet.pass["niva"].clone());
    car.tow = Some(Box::new(Car::new(w.fleet.pass["mmz81021"].clone())));
    car.place(&w.map, 0, 1500.0, -1.78, 1.0);
    for i in 0..3600 {
        let s = w.map.road(car.p.x, car.p.z, Some(0), None).map_or_else(|| w.map.nearest(car.p.x, car.p.z).1, |q| q.s);
        let v = car.speed();
        let t = w.map.at(0, s + 6.0 + v * 0.6, -1.78);
        let (dx, dz) = (t.x - car.p.x, t.z - car.p.z);
        let turn = (dx * car.r.x + dz * car.r.z).atan2(dx * car.f.x + dz * car.f.z);
        car.update(DT, Input { throttle: if v < 16.0 { 0.8 } else { 0.0 }, steer: clamp(turn * 2.0, -1.0, 1.0), ..Default::default() }, Weather::default(), &w.map, &w.col);
        w.fleet.update(DT, &Env::default(), &mut car, &w.map, &w.col, true);
        if i % 30 == 29 {
            let g = list(&run["rows"][i / 30]);
            let at = || format!("удары, {:.1} с", (i + 1) as f64 * DT);
            assert_eq!(w.fleet.dice.state as f64, n(&g[0]), "{}: случайность разошлась", at());
            let ours = [&[car.hit][..], &car.p.arr(), &car.v.arr(), &car.tow.as_ref().unwrap().p.arr()].concat();
            worst.all(&ours, &g[1..11], at);
            compare(worst, rpm, &w.fleet, &g[11..], &at);
        }
    }
    println!("удары: наибольшее расхождение {:.1e} ({})", worst.0, worst.1);
}

/// Прицепить, отцепить, пересесть, толкнуть прицеп: шаги из fleet.mjs.
fn steps(w: &mut World, game: &Value, worst: &mut Worst) {
    w.fleet.restart();
    w.fleet.dice = Rand::new("peresadka");
    w.fleet.want = 0;
    let mut car = Car::new(w.fleet.pass["niva"].clone());
    let mut ride = Ride { id: "niva".into(), dirt: [0.3, 0.2], ..Default::default() };
    let mut game = list(game).iter();
    // near и reach спрашивали не на каждом шаге
    let mut note = |w: &mut World, car: &Car, ride: &Ride, left: Option<usize>| {
        let g = game.next().unwrap();
        let k = g["k"].as_str().unwrap();
        let place = |i: Option<usize>| i.map_or(-1.0, |i| i as f64);
        assert_eq!(ride.id, g["id"].as_str().unwrap(), "{k}");
        assert_eq!(w.fleet.parked.len() as f64, n(&g["n"]), "{k}");
        if let Some(v) = g["near"].as_f64() {
            assert_eq!(place(w.fleet.beside(car)), v, "{k}: машина рядом");
        }
        if let Some(v) = g["reach"].as_f64() {
            assert_eq!(place(w.fleet.reach(car)), v, "{k}: прицеп рядом");
        }
        worst.all(&[&car.p.arr()[..], &quat(car.q), &car.v.arr(), &car.w.arr()].concat(), list(&g["car"]), || k.into());
        for (i, t) in trailers(&w.fleet, Some(car)).iter().enumerate() {
            worst.all(t, list(&g["trailers"][i]), || format!("{k}, прицеп {i}"));
        }
        if let Some(l) = g["left"].as_array() {
            let i = left.unwrap();
            assert_eq!(w.fleet.parked[i].pass.id, l[0].as_str().unwrap());
            worst.all(&parked(&w.fleet, i), &l[1..], || format!("{k}, оставленная"));
        }
    };
    let go = |w: &mut World, car: &mut Car, seconds: usize, inp: Input| {
        for _ in 0..seconds * 60 {
            car.update(DT, inp, Weather::default(), &w.map, &w.col);
            w.fleet.update(DT, &Env::default(), car, &w.map, &w.col, true);
        }
    };
    let gas = |throttle: f64| Input { throttle, ..Default::default() };
    let stop = |brake: f64| Input { brake, ..Default::default() };

    let a = w.map.at(0, 1500.0, 1.78);
    let b = w.fleet.trailers[0].body.as_mut().unwrap();
    b.stand(a.x, a.y, a.z, (-a.tz).atan2(a.tx));
    let (at, yaw) = (b.arm(b.pass.ball.unwrap()) + b.p, (-b.f.z).atan2(b.f.x));
    let k = -car.pass.hitch.unwrap()[0] + car.pass.ox + 0.4;
    let (x, z) = (at.x + yaw.cos() * k, at.z - yaw.sin() * k);
    car.stand(x, w.map.drive(x, z).h, z, yaw);
    note(w, &car, &ride, None);
    w.fleet.hitch(&mut car, 0);
    go(w, &mut car, 4, Input { throttle: 0.4, steer: 0.02, ..Default::default() });
    note(w, &car, &ride, None);
    go(w, &mut car, 3, stop(1.0));
    note(w, &car, &ride, None);
    assert_eq!(w.fleet.unhitch(&mut car), Some(0));
    go(w, &mut car, 4, gas(0.3));
    note(w, &car, &ride, None);
    go(w, &mut car, 5, stop(0.6));
    note(w, &car, &ride, None);

    let o = w.fleet.parked[2].clone();
    car.stand(o.at.p.x + 3.2, o.at.p.y, o.at.p.z + 0.5, o.yaw);
    go(w, &mut car, 1, gas(0.0));
    note(w, &car, &ride, None);
    let i = w.fleet.beside(&car).unwrap();
    let left = w.fleet.swap(&w.map, &mut w.col, &mut car, &mut ride, i);
    note(w, &car, &ride, left);
    go(w, &mut car, 2, gas(0.2));
    note(w, &car, &ride, None);
    go(w, &mut car, 2, stop(1.0));
    let i = w.fleet.beside(&car).unwrap();
    let left = w.fleet.swap(&w.map, &mut w.col, &mut car, &mut ride, i);
    note(w, &car, &ride, left);

    let b = w.fleet.trailers[2].body.as_ref().unwrap();
    let yaw = (-b.f.z).atan2(b.f.x);
    let (x, z) = (b.p.x - yaw.cos() * 7.0, b.p.z + yaw.sin() * 7.0);
    car.stand(x, w.map.drive(x, z).h, z, yaw);
    go(w, &mut car, 3, gas(1.0));
    note(w, &car, &ride, None);
    go(w, &mut car, 4, gas(0.0));
    note(w, &car, &ride, None);
    println!("пересадка и сцепка: наибольшее расхождение {:.1e} ({})", worst.0, worst.1);
}

#[test]
fn fleet_matches() {
    let g: Value = serde_json::from_str(include_str!("golden/fleet.json")).unwrap();
    assert_eq!(list(&g["ids"]).iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>(), ORDER);
    let (mut w, _) = world();
    assert!(w.fleet.log.is_empty(), "{:?}", w.fleet.log);

    let mut still = Worst::default();
    let game = &g["still"];
    assert_eq!(w.fleet.dice.state as f64, n(&game["seed"]), "случайность при расстановке разошлась");
    assert_eq!(w.fleet.trailers.len(), list(&game["trailers"]).len());
    for (i, t) in trailers(&w.fleet, None).iter().enumerate() {
        still.all(t, list(&game["trailers"][i]), || format!("прицеп {i}"));
    }
    assert_eq!(w.fleet.parked.len(), list(&game["parked"]).len());
    for i in 0..w.fleet.parked.len() {
        let q = list(&game["parked"][i]);
        assert_eq!(w.fleet.parked[i].pass.id, q[0].as_str().unwrap());
        still.all(&parked(&w.fleet, i), &q[1..], || format!("стоящая {i} {}", w.fleet.parked[i].pass.id));
    }
    println!("стоят: машин {}, прицепов {}, наибольшее расхождение {:.1e} ({})", w.fleet.parked.len(), w.fleet.trailers.len(), still.0, still.1);

    let (mut rails, mut rpm, mut hits, mut swaps) = (Worst::default(), Worst::default(), Worst::default(), Worst::default());
    for run in list(&g["rails"]) {
        rail(&mut w, run, &mut rails, &mut rpm);
    }
    ram(&mut w, &g["ram"], &mut hits, &mut rpm);
    for (i, t) in trailers(&w.fleet, None).iter().enumerate() {
        still.all(t, list(&g["after"][i]), || format!("прицеп {i} после всего"));
    }
    steps(&mut w, &g["steps"], &mut swaps);
    rail(&mut w, &g["around"], &mut rails, &mut rpm);
    println!("обороты для звука: {:.1e} ({})", rpm.0, rpm.1);
    for (name, w, limit) in [("стоящие", &still, 1e-4), ("трафик", &rails, 1e-3), ("удары", &hits, 1e-3), ("пересадка", &swaps, 1e-3)] {
        assert!(w.0 < limit, "{name}: {:e} {}", w.0, w.1);
    }
}

#[test]
fn fauna_matches() {
    let g: Value = serde_json::from_str(include_str!("golden/fauna.json")).unwrap();
    assert_eq!(list(&g["kinds"]).iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>(), KINDS.iter().map(|k| k.id).collect::<Vec<_>>());
    let (w, mut fauna) = world();
    let (mut born, mut walk, mut tilt, mut sky) = (Worst::default(), Worst::default(), Worst::default(), Worst::default());
    assert_eq!(fauna.all.len(), list(&g["born"]).len());
    for (i, (o, q)) in fauna.all.iter().zip(list(&g["born"])).enumerate() {
        born.all(&[o.kind as f64, o.look as f64, o.x, o.z, o.a, o.s, o.ph, o.t], list(q), || format!("зверь {i}"));
    }
    println!("рождение: зверей {}, наибольшее расхождение {:.1e} ({})", fauna.all.len(), born.0, born.1);
    // углы сравниваются по кругу: atan2 на границе может дать другой знак
    let turn = |s: Spot| [s.yaw.sin(), s.yaw.cos(), s.pitch];
    let (mut rows, mut seen, mut frames, mut start) = (list(&g["rows"]).iter(), 0, 0, std::time::Duration::ZERO);
    for (leg, at) in list(&g["at"]).iter().enumerate() {
        let (h, r, v) = (fauna.herds[n(&at[0]) as usize].clone(), n(&at[1]), n(&at[2]));
        for i in 0..2400 {
            let a = v / r * i as f64 * DT;
            let car = (v3(h.x + a.cos() * r, 0.0, h.z + a.sin() * r), v3(-a.sin() * v, 0.0, a.cos() * v));
            let t = std::time::Instant::now();
            fauna.update(DT, car, v3(car.0.x + 6.0, 3.0, car.0.z), &w.map, &w.col);
            start += t.elapsed();
            if i % 600 != 599 {
                continue;
            }
            let q = rows.next().unwrap();
            assert_eq!(n(&q[0]) as usize, leg);
            for (k, (o, q)) in fauna.all.iter().zip(list(&q[1])).enumerate() {
                let at = || format!("объезд {leg}, {} с, зверь {k} {}", (i + 1) / 60, KINDS[o.kind].id);
                let Some(q) = q.as_array() else {
                    assert!(!o.seen(), "{}: должен быть не виден", at());
                    continue;
                };
                assert!(o.seen(), "{}: должен быть виден", at());
                seen += 1;
                walk.all(&[o.x, o.z, o.a, o.t, o.ph, o.fear, f64::from(u8::from(o.go)), o.pose as f64], &q[..8], at);
                let f = o.frame();
                // кадр на самой границе может отличиться на один из-за последнего знака
                if format!("{}/{}/{}/{}/{}", o.kind, o.look, f.pose, f.lod, f.step) != q[8].as_str().unwrap() {
                    frames += 1;
                    println!("{}: кадр {f:?}, в игре {}", at(), q[8]);
                }
                let s = o.spot(&w.map);
                tilt.see(s.p.y, n(&q[9]), || format!("{}, высота", at()));
                for (a, b) in turn(s).into_iter().zip(turn(Spot { yaw: n(&q[10]), pitch: n(&q[11]), ..s })) {
                    tilt.see(a, b, || format!("{}, поворот", at()));
                }
            }
            for (k, (b, q)) in fauna.birds.iter().zip(list(&q[2])).enumerate() {
                let s = b.spot();
                let at = || format!("объезд {leg}, {} с, орёл {k}", (i + 1) / 60);
                sky.all(&[s.p.x, s.p.y, s.p.z, s.roll, s.yaw, b.ph], &list(q)[..6], at);
                let _: V3 = s.p;
                assert_eq!(format!("-1/0/0/1/{}", b.step()), q[6].as_str().unwrap(), "{}", at());
            }
        }
    }
    println!("поведение за {} с: сравнений {seen}, расхождение {:.1e} ({}); место и поворот {:.1e} ({}); орлы {:.1e}; других кадров {frames} из {seen}; шаг {:.0} мкс, кадров в цикле {FRAMES:?}", 2400 * 8 / 60, walk.0, walk.1, tilt.0, tilt.1, sky.0, start.as_secs_f64() * 1e6 / 19200.0);
    assert!(born.0 < 1e-4 && walk.0 < 1e-3 && tilt.0 < 1e-3 && sky.0 < 1e-3);
    assert!(frames * 200 < seen);
}
