//! Сверка с браузерной игрой: буферы, формулы кадра, разовые звуки и ноты радио. Эталон снят tools/export/audio.mjs.
use serde_json::Value;
use sputnik_mixer::{
    Air, Bank, Car, Ear, Mixer, Mode, Near, Other, Snd, State, Wheel,
    bank::{ENGINES, Sound},
    cars::{Motors, Ring},
    radio::{Note, Seq},
    state::Surface,
};
use std::{path::PathBuf, sync::Arc};

fn golden() -> Value {
    serde_json::from_str(include_str!("golden/audio.json")).unwrap()
}
fn bank() -> Bank {
    Bank::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio")).unwrap()
}
fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn list(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(n).collect()
}
fn three(v: &[f64]) -> [f64; 3] {
    [v[0], v[1], v[2]]
}

/// Наибольшее расхождение и где оно.
struct Worst(f64, String);
impl Worst {
    fn see(&mut self, a: f64, b: f64, at: impl Fn() -> String) {
        let d = (a - b).abs() / b.abs().max(1.0);
        if d > self.0 || d.is_nan() {
            *self = Worst(d, format!("{}: Rust {a}, игра {b}", at()));
        }
    }
}

fn same(name: &str, ours: &Sound, game: &Value, w: &mut Worst) {
    assert_eq!(ours.rate, n(&game["rate"]), "{name}");
    let ch = game["ch"].as_array().unwrap();
    assert_eq!(ours.ch.len(), ch.len(), "каналов в {name}");
    for (x, g) in ours.ch.iter().zip(ch) {
        assert_eq!(x.len() as f64, n(&g["n"]), "отсчётов в {name}");
        let rms = (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len() as f64).sqrt();
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs())) as f64;
        w.see(rms, n(&g["rms"]), || format!("{name}, RMS"));
        w.see(peak, n(&g["peak"]), || format!("{name}, пик"));
        for q in g["some"].as_array().unwrap() {
            let i = n(&q[0]) as usize;
            w.see(x[i] as f64, n(&q[1]), || format!("{name}, отсчёт {i}"));
        }
    }
}

#[test]
fn sounds_match() {
    let (g, b) = (golden(), bank());
    let mut w = Worst(0.0, String::new());
    let all = g["sounds"].as_array().unwrap();
    assert_eq!(all.len(), b.sounds.len());
    for (s, q) in b.sounds.iter().zip(all) {
        same(q["name"].as_str().unwrap(), s, q, &mut w);
    }
    println!("синтез и записи: буферов {}, наибольшее расхождение {:e}, {}", all.len(), w.0, w.1);
    // эталон это Float32Array: расхождение меньше точности самого числа
    assert!(w.0 < 1e-6, "{}", w.1);
    // уровни из таблиц 2.5 и 11.2
    use Snd::*;
    for (s, want) in [(Start, 0.129), (Dstart, 0.147), (Kick, 0.091), (Horn, 0.2), (Vhorn, 0.2), (Bhorn, 0.2), (Gravel, 0.16), (White, 0.2), (Pink, 0.2), (Low, 0.2), (Stones, 0.16), (Squeal, 0.15), (Rain, 0.16), (Roof, 0.16), (River, 0.16)] {
        for x in &b.get(s).ch {
            let rms = (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len() as f64).sqrt();
            assert!((rms - want).abs() < 0.001, "{s:?}: RMS {rms:.4}, в таблице {want}");
        }
    }

    let mut w = Worst(0.0, String::new());
    let mut count = 0;
    for (name, takes) in ENGINES.iter().zip(&b.engines) {
        let l = g["engines"][name].as_array().unwrap();
        assert_eq!(l.len(), takes.len(), "{name}");
        for (t, q) in takes.iter().zip(l) {
            assert_eq!(t.rpm, n(&q["ref"]), "{name}");
            same(&format!("{name} {}", t.rpm), &t.sound, q, &mut w);
            // раздел 2.4: уровень всех петель 0,180
            let x = &t.sound.ch[0];
            let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            assert!((rms - 0.180).abs() < 0.001, "{name} {}: RMS {rms}", t.rpm);
            count += 1;
        }
    }
    println!("петли моторов: {count}, наибольшее расхождение {:e}, {}", w.0, w.1);
    assert_eq!(count, 72);
    assert!(w.0 < 1e-6, "{}", w.1);
}

fn surface(v: &Value) -> Surface {
    serde_json::from_value(v.clone()).unwrap()
}

/// Кадр эталона: между ключами числа меняются линейно.
fn state(a: &Value, b: &Value, t: f64) -> State {
    let x = |k: &str| -> Vec<f64> { list(&a["x"][k]).iter().zip(list(&b["x"][k])).map(|(p, q)| p + (q - p) * t).collect() };
    let yes = |k: &str| n(&a[k]) != 0.0;
    let (v, slip) = (x("num"), x("slip"));
    State {
        dt: n(&a["dt"]),
        mode: match a["mode"].as_str().unwrap() {
            "menu" => Mode::Menu,
            "pause" => Mode::Pause,
            "photo" => Mode::Photo,
            _ => Mode::Drive,
        },
        ear: Ear { pos: three(&x("ear")), dir: three(&x("dir")), hood: yes("hood") },
        car: Car {
            voice: n(&a["voice"]) as u8 % 18,
            pos: three(&x("pos")),
            vel: three(&x("vel")),
            kmh: v[0],
            rpm: v[1],
            red: v[2],
            gear: match a["gear"].as_str().unwrap() {
                "N" => 0,
                "R" => -1,
                g => g.parse().unwrap(),
            },
            throttle: v[3],
            slip: v[4],
            hit: 0.0,
            jolt: 0.0,
            engine: yes("engine"),
            horn: yes("horn"),
            blink: yes("blink"),
            wipers: n(&a["wipers"]) as u8,
            wheels: std::array::from_fn(|i| Wheel { ground: n(&a["ground"][i]) != 0.0, slip: slip[i], surface: surface(&a["surface"][i]) }),
        },
        other: Some(Other { voice: n(&a["ovoice"]) as u8, key: n(&a["okey"]) as u32, pos: three(&x("opos")), vel: three(&x("ovel")), kmh: v[5], rpm: v[6], horn: yes("ohorn") }),
        air: Air { time: v[7], night: v[8], rain: v[9], snow: v[10], wet: v[11], snow_cover: v[12], wind: v[13], thunder_in: 0.0 },
        near: Near { river: v[14], village: v[15], forest: v[16] },
        ..State::default()
    }
}

fn voice(m: &mut Motors) -> Vec<f64> {
    let m = m.now().unwrap();
    [m.out.goal].into_iter().chain(m.loops[..m.n].iter().flat_map(|l| [l.gain.goal, l.rate.goal])).collect()
}
fn horns(l: &[Ring; 3]) -> impl Iterator<Item = f64> + '_ {
    l.iter().flat_map(|r| [r.gain.goal, r.rate.goal])
}

/// 60 секунд случайной езды: все цели громкостей, скоростей и частот, все разовые звуки с их случайными числами.
#[test]
fn rules_match() {
    let g = golden();
    let mut m = Mixer::new(Arc::new(bank()), 48000.0);
    m.mind.r.state = 4242;
    m.log = Vec::with_capacity(10000);
    let (keys, frames) = (g["keys"].as_array().unwrap(), n(&g["frames"]) as usize);
    let mut rows = g["rows"].as_array().unwrap().iter();
    let mut shots = g["shots"].as_array().unwrap().iter();
    let (mut w, mut ws) = (Worst(0.0, String::new()), Worst(0.0, String::new()));
    let (mut time, mut frame, mut numbers, mut heard, mut vy) = (0.0, 0, 0, 0, 0.0f64);
    let mut out = [0.0f32; 256];
    for k in 0..keys.len() - 1 {
        for j in 0..frames {
            let mut s = state(&keys[k], &keys[k + 1], j as f64 / frames as f64);
            s.car.hit = if j == 3 { n(&keys[k]["hit"]) } else { 0.0 };
            s.air.thunder_in = if j == 7 { n(&keys[k]["thunder"]) } else { 0.0 };
            s.car.jolt = (s.car.vel[1] - vy).abs();
            vy = s.car.vel[1];
            time += s.dt;
            // звук считается до того же времени, что currentTime в эталоне
            while m.now() + 1e-9 < (time * 48000.0 / 128.0).floor() * 128.0 / 48000.0 {
                m.render(&mut out);
            }
            m.update(&s);
            for q in m.log.drain(..) {
                let e = list(shots.next().expect("лишний разовый звук"));
                assert_eq!((frame as f64, q.snd as usize as f64), (e[0], e[1]), "кадр {frame}: {q:?}, а в игре {e:?}");
                for (i, (a, b)) in [q.gain, q.rate, q.pan, q.wait, q.low, q.echo].into_iter().zip(&e[2..]).enumerate() {
                    ws.see(a, *b, || format!("кадр {frame}, {:?}, число {i}", q.snd));
                }
                heard += 1;
            }
            if frame % 5 == 4 {
                let row = rows.next().unwrap();
                let bus: Vec<f64> = m.faders.iter().map(|f| f.mode.goal).collect();
                let mind = m.mind.view();
                let own = [m.own.f1.f.goal, m.own.f2.f.goal, m.own.out.goal, m.own.pan.goal].into_iter().chain(horns(&m.own.horns)).collect::<Vec<_>>();
                let own = [own, voice(&mut m.own.motors)].concat();
                let other = [m.other.out.goal, m.other.low.f.goal, m.other.pan.goal].into_iter().chain(horns(&m.other.horns)).collect::<Vec<_>>();
                let other = [other, voice(&mut m.other.motors)].concat();
                let beds: Vec<f64> = m.beds.iter().flat_map(|b| [b.ring.gain.goal, b.ring.rate.goal].into_iter().chain(b.eq.iter().flatten().map(|q| q.f.goal)).collect::<Vec<_>>()).collect();
                for (name, ours) in [("bus", bus), ("mind", mind), ("own", own), ("other", other), ("beds", beds)] {
                    let game = list(&row[name]);
                    assert_eq!(ours.len(), game.len(), "{name}, кадр {frame}");
                    for (i, (a, b)) in ours.iter().zip(&game).enumerate() {
                        w.see(*a, *b, || format!("кадр {frame}, {name}[{i}]"));
                        numbers += 1;
                    }
                }
            }
            frame += 1;
        }
    }
    println!("формулы кадра: {numbers} чисел в {frame} кадрах ({time:.0} с), наибольшее расхождение {:e}, {}", w.0, w.1);
    println!("разовые звуки: {heard}, наибольшее расхождение {:e}, {}", ws.0, ws.1);
    assert!(shots.next().is_none(), "в игре разовых звуков больше");
    // эталон записан десятью знаками
    assert!(w.0 < 1e-8, "{}", w.1);
    assert!(ws.0 < 1e-8, "{}", ws.1);
}

/// Полторы минуты каждой станции: те же ноты в то же время.
#[test]
fn radio_matches() {
    let g = golden();
    for (k, game) in g["notes"].as_array().unwrap().iter().enumerate() {
        let (mut seq, mut ours, mut now) = (Seq::new(k), Vec::<Note>::new(), 0.0);
        while now < 90.0 {
            seq.run(now, &mut |q| ours.push(q));
            now += 0.1;
        }
        let game = game.as_array().unwrap();
        assert_eq!(ours.len(), game.len(), "станция {k}");
        let mut w = Worst(0.0, String::new());
        for (i, (q, e)) in ours.iter().zip(game).enumerate() {
            let e = list(e);
            assert_eq!(q.snd as usize as f64, e[0], "станция {k}, нота {i}: {q:?}");
            for (j, (a, b)) in [q.midi, q.t, q.vel, q.pan, q.dur, q.atk].into_iter().zip(&e[1..]).enumerate() {
                w.see(a, *b, || format!("станция {k}, нота {i}, число {j}"));
            }
        }
        println!("станция {k}: нот {}, наибольшее расхождение {:e}, {}", ours.len(), w.0, w.1);
        assert!(w.0 < 1e-8, "{}", w.1);
    }
}
