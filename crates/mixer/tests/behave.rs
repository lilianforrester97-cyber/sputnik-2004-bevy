//! Поведение микшера без эталона: тон мотора, щелчки, громкости по таблицам из docs/spec-audio.md, память и скорость счёта.
use sputnik_core::kit::Rand;
use sputnik_mixer::{
    Bank, Mixer, Mode, Msg, Other, State, Ui,
    cars::{Motor, VOICES},
    mixer::Bed,
    node::{N, Press},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

/// Считает обращения к памяти в своём потоке.
struct Count;
thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let _ = ASKED.try_with(|n| n.set(n.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static MEMORY: Count = Count;

const FS: f64 = 48000.0;

fn bank() -> Arc<Bank> {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    BANK.get_or_init(|| Arc::new(Bank::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio")).unwrap())).clone()
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len() as f64).sqrt()
}
/// Без радио и без птиц: ночью они молчат, а сверчкам нужна темнота.
fn quiet() -> State {
    let mut s = State { radio: None, ..State::default() };
    s.air.time = 0.0;
    s
}
/// `seconds` секунд при постоянном состоянии, 60 кадров в секунду.
fn run(m: &mut Mixer, s: &State, seconds: f64) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..(seconds * 60.0) as usize {
        m.update(s);
        let mut x = [0.0; 1600];
        m.render(&mut x);
        out.extend(x);
    }
    out
}

/// Один мотор без дороги и фильтров.
fn motor(voice: u8, rpm: f64, seconds: f64) -> Vec<f32> {
    let b = bank();
    let mut m = Motor::new(voice, &b, &mut Rand { key: String::new(), state: 7 }, FS);
    let mut out = Vec::new();
    for _ in 0..(seconds * FS) as usize / N {
        m.turn(&b, rpm);
        let mut x = [0.0f32; N];
        m.run(&b, FS, &mut x);
        out.extend(x);
    }
    out
}

/// Энергия на частоте `f`, окно Ханна. `fs` частота отсчётов `x`.
fn tone(x: &[f32], f: f64, fs: f64) -> f64 {
    let (w, n) = (std::f64::consts::TAU * f / fs, x.len() as f64);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let i = i as f64;
        let k = *v as f64 * (0.5 - 0.5 * (std::f64::consts::TAU * i / n).cos());
        re += k * (w * i).cos();
        im += k * (w * i).sin();
    }
    (re * re + im * im) / (n * n)
}

/// Обороты по звуку: частоты, кратные половине оборота, должны собрать больше всего энергии.
#[test]
fn pitch_follows_rpm() {
    let mut worst = (0.0f64, String::new());
    for (voice, rpms) in [(0, [1000.0, 3000.0, 6000.0]), (2, [900.0, 2600.0, 4800.0]), (6, [1200.0, 2400.0, 3600.0]), (13, [700.0, 1200.0, 2000.0]), (16, [1100.0, 2100.0, 3900.0])] {
        for rpm in rpms {
            let x = motor(voice, rpm, 1.5);
            // нужны частоты до 1 кГц: хватает каждого двенадцатого отсчёта, усреднённого с соседями
            let x: Vec<f32> = x[24000..].chunks_exact(12).map(|c| c.iter().sum::<f32>() / 12.0).collect();
            let comb = |r: f64| (1..=20).map(|h| tone(&x, r / 120.0 * h as f64, FS / 12.0)).sum::<f64>();
            let best = (-40..=40).map(|k| rpm * (1.0 + k as f64 * 0.001)).map(|r| (comb(r), r)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let off = (best.1 / rpm - 1.0).abs();
            println!("{:>16} {rpm:>5} об/мин: по звуку {:.0}, {:+.2} %", VOICES[voice as usize].id, best.1, (best.1 / rpm - 1.0) * 100.0);
            if off > worst.0 {
                worst = (off, format!("{} {rpm}", VOICES[voice as usize].id));
            }
        }
    }
    println!("наибольшая ошибка тона {:.2} %, {}", worst.0 * 100.0, worst.1);
    assert!(worst.0 <= 0.01);
}

/// Самый резкий излом волны: щелчок виден как излом больше обычного.
fn kink(x: &[f32]) -> f32 {
    let l: Vec<f32> = x.iter().step_by(2).copied().collect();
    l.windows(3).fold(0.0, |m, w| m.max((w[0] - 2.0 * w[1] + w[2]).abs()))
}

/// Скачок оборотов и газа, выключение: излом не больше, чем в ровном звуке на тех оборотах, через которые он проходит.
/// Сравнивать только с концами нельзя: по пути звучат петли поярче, это сама запись. Такой же скачок есть в сцене jumps из браузера.
#[test]
fn no_clicks() {
    let mut worst = (0.0f32, String::new());
    for voice in 0..18u8 {
        let mut m = Mixer::new(bank(), FS);
        let mut s = quiet();
        s.car.voice = voice;
        let set = |s: &mut State, rpm: f64, gas: f64| (s.car.rpm, s.car.throttle) = (rpm, gas);
        set(&mut s, 1800.0, 1.0);
        run(&mut m, &s, 1.5);
        let steady: Vec<(f64, f32)> = [900.0, 1400.0, 1800.0, 2300.0, 2800.0, 3400.0, 4000.0, 4600.0, 5200.0]
            .into_iter()
            .map(|rpm| {
                set(&mut s, rpm, 1.0);
                run(&mut m, &s, 0.5);
                (rpm, kink(&run(&mut m, &s, 1.0)))
            })
            .collect();
        for (from, to) in [((1800.0, 1.0), (4600.0, 1.0)), ((4600.0, 1.0), (2300.0, 0.0)), ((2300.0, 0.0), (900.0, 0.0)), ((900.0, 0.0), (5200.0, 1.0))] {
            set(&mut s, from.0, from.1);
            run(&mut m, &s, 1.0);
            set(&mut s, to.0, to.1);
            let jump = kink(&run(&mut m, &s, 0.4));
            let way = steady.iter().filter(|q| q.0 >= from.0.min(to.0) && q.0 <= from.0.max(to.0)).fold(0.0f32, |m, q| m.max(q.1));
            let k = jump / way;
            if k > worst.0 {
                worst = (k, format!("{} {from:?} -> {to:?}", VOICES[voice as usize].id));
            }
        }
    }
    println!("скачки оборотов: излом в {:.2} раза от ровного звука, {}", worst.0, worst.1);
    assert!(worst.0 < 1.5, "{}", worst.1);

    // выключение и включение окна
    let mut m = Mixer::new(bank(), FS);
    let mut s = quiet();
    (s.car.rpm, s.car.throttle) = (3000.0, 1.0);
    run(&mut m, &s, 3.0);
    let calm = kink(&run(&mut m, &s, 1.0));
    s.off = true;
    let fade = run(&mut m, &s, 1.0);
    let still = rms(&run(&mut m, &s, 0.5));
    let t = m.now();
    s.off = false;
    let back = run(&mut m, &s, 1.0);
    println!("окно свёрнуто: излом {:.2} от ровного, потом {still:e}; возврат {:.2}", kink(&fade) / calm, kink(&back) / calm);
    assert_eq!(still, 0.0);
    assert!(kink(&fade) < calm * 1.3 && kink(&back) < calm * 1.3);
    assert!(m.now() > t && rms(&back[48000..]) > 0.01);
}

/// Между соседними петлями громкость не проваливается: медленный разгон, куски по 50 мс.
#[test]
fn no_gaps_between_loops() {
    let b = bank();
    let mut low = (0.0f64, String::new());
    for (voice, v) in VOICES.iter().enumerate() {
        let takes = &b.engines[v.bank];
        for pair in takes.windows(2) {
            let mid = (pair[0].rpm * pair[1].rpm).sqrt();
            let level = |rpm| rms(&motor(voice as u8, rpm, 1.6)[24000..]);
            let (a, c, z) = (level(pair[0].rpm), level(mid), level(pair[1].rpm));
            let d = db(c) - (db(a) + db(z)) / 2.0;
            if d < low.0 {
                low = (d, format!("{} {mid:.0} об/мин", v.id));
            }
        }
    }
    println!("самый глубокий провал между петлями {:.1} дБ, {}", low.0, low.1);
    // соседние петли складываются по мощности, но на низких частотах могут частично гасить друг друга
    assert!(low.0 > -3.0, "{}", low.1);
}

/// Таблица раздела 4: кривая компрессора и автоусиление.
#[test]
fn press_table() {
    let p = Press::new(FS);
    for (x, want) in [(-40.0, -40.0), (-20.0, -20.0), (-15.0, -15.0), (-12.0, -12.3), (-9.0, -10.1), (-6.0, -8.5), (-3.0, -7.4), (0.0, -6.5)] {
        let y = db(p.shape(10f32.powf(x / 20.0)) as f64);
        assert!((y - want).abs() < 0.06, "вход {x} дБ: {y:.2}, в таблице {want}");
    }
    // установившийся уровень тихого тона: автоусиление +3,9 дБ
    let mut p = Press::new(FS);
    let mut last = 0.0f32;
    for b in 0..400 {
        let mut x = [[0.0f32; N]; 2];
        for i in 0..N {
            x[0][i] = 0.05 * (std::f32::consts::TAU * 440.0 * (b * N + i) as f32 / FS as f32).sin();
        }
        p.run(&mut x);
        last = if b < 300 { 0.0 } else { x[0].iter().fold(last, |m, v| m.max(v.abs())) };
    }
    println!("автоусиление {:.2} дБ", db(last as f64 / 0.05));
    assert!((db(last as f64 / 0.05) - 3.9).abs() < 0.05);
}

/// Таблицы разделов 4, 6.4 и 8: режимы, расстояние до своей и чужой машины.
#[test]
fn loudness_tables() {
    let mut m = Mixer::new(bank(), FS);
    let mut s = quiet();
    for (mode, want) in [(Mode::Menu, [0.0, 1.0, 1.0]), (Mode::Pause, [0.08, 0.25, 0.6]), (Mode::Photo, [1.0; 3]), (Mode::Drive, [1.0; 3])] {
        s.mode = mode;
        m.update(&s);
        assert_eq!(m.faders.each_ref().map(|f| f.mode.goal), want, "{mode:?}");
    }
    // гудок: 0,85 * near
    s.car.horn = true;
    for (d, near) in [(1.0, 1.12), (5.0, 1.087), (6.1, 1.028), (9.6, 0.860), (15.0, 0.660), (30.0, 0.363), (60.0, 0.166)] {
        s.ear.pos = [-d, 0.0, 0.0];
        m.update(&s);
        let got = m.own.horns[0].gain.goal / 0.85;
        assert!((got - near).abs() < 0.006 * near, "{d} м: {got:.3}, в таблице {near}");
    }
    s.ear.pos = [0.0; 3];
    for (d, a, cut) in [(5.0, 0.524, 6470.0), (10.0, 0.355, 5823.0), (20.0, 0.216, 4737.0), (50.0, 0.099, 2676.0), (100.0, 0.052, 1301.0), (140.0, 0.038, 932.0), (180.0, 0.017, 789.0), (230.0, 0.0, 727.0)] {
        s.other = Some(Other { voice: 2, key: 1, pos: [d, 0.0, 0.0], vel: [0.0; 3], kmh: 60.0, rpm: 2000.0, horn: false });
        m.update(&s);
        assert!((m.other.out.goal / 1.5 - a).abs() < 0.001, "{d} м: громкость {}", m.other.out.goal / 1.5);
        assert!((m.other.low.f.goal / cut - 1.0).abs() < 0.006, "{d} м: срез {}", m.other.low.f.goal);
    }
}

/// Газ громче и ярче, чем без газа; в паузе мотор почти не слышен, в меню молчит; ползунок действует.
#[test]
fn loudness_behaves() {
    let level = |f: &dyn Fn(&mut State)| {
        let mut m = Mixer::new(bank(), FS);
        let mut s = quiet();
        (s.car.rpm, s.car.throttle) = (3000.0, 1.0);
        run(&mut m, &s, 2.0);
        f(&mut s);
        run(&mut m, &s, 2.0);
        db(rms(&run(&mut m, &s, 1.0)))
    };
    let full = level(&|_| {});
    let coast = level(&|s| s.car.throttle = 0.0);
    let pause = level(&|s| s.mode = Mode::Pause);
    let menu = level(&|s| s.mode = Mode::Menu);
    let half = level(&|s| s.volume.engine = 0.4);
    let mute = level(&|s| s.volume.master = 0.0);
    println!("мотор 3000 об/мин: газ {full:.1} дБ, без газа {coast:.1}, пауза {pause:.1}, меню {menu:.1}, ползунок вдвое ниже {half:.1}, громкость ноль {mute:.1}");
    assert!(full - coast > 2.0 && full - pause > 17.0 && menu < -60.0 && mute < -100.0);
    assert!((3.0..6.1).contains(&(full - half)));
}

/// Встречная: тон падает при разъезде, сторона верная, за 230 м тишина.
#[test]
fn passing_car() {
    let b = bank();
    let mut m = Mixer::new(b.clone(), FS);
    let mut s = quiet();
    // своя машина молчит, слышна только чужая
    s.car.engine = false;
    let mut at = |x: f64, z: f64, seconds: f64| {
        s.other = Some(Other { voice: 2, key: 1, pos: [x - 6.0, 1.9, z], vel: [-25.0, 0.0, 0.0], kmh: 90.0, rpm: 2500.0, horn: false });
        run(&mut m, &s, seconds)
    };
    let near = at(20.0, -4.0, 1.0);
    let side = |x: &[f32]| {
        let e = |c: usize| rms(&x[x.len() / 2..].iter().skip(c).step_by(2).copied().collect::<Vec<_>>());
        db(e(1)) - db(e(0))
    };
    // камера смотрит вдоль +X, вправо это +Z
    let left = side(&near);
    let right = side(&at(20.0, 14.0, 1.0));
    let far = rms(&at(260.0, 0.0, 2.0)[96000..]);
    let _ = at;
    let mut rate = |x: f64| {
        s.other = Some(Other { voice: 2, key: 1, pos: [x - 6.0, 1.9, 0.0], vel: [-25.0, 0.0, 0.0], kmh: 90.0, rpm: 2500.0, horn: false });
        m.update(&s);
        m.other.motors.now().unwrap().loops[0].rate.goal
    };
    let (come, gone) = (rate(30.0), rate(-30.0));
    println!("чужая машина: слева {left:.1} дБ, справа {right:.1} дБ, за 230 м {far:e}, тон после разъезда {:.3} от прежнего", gone / come);
    assert!(left < -0.5 && right > 0.5 && far < 1e-4);
    assert!((gone / come - (340.0 - 25.0) / (340.0 + 25.0)).abs() < 1e-3);
}

/// Всё сразу: своя и чужая машина, гроза, радио, удары, кнопки, смена машины. Без обращений к памяти и быстрее, чем звучит.
#[test]
fn no_allocations_and_fast() {
    let mut m = Mixer::new(bank(), FS);
    let mut r = Rand::new("звук");
    let mut out = [0.0f32; 1600];
    let (mut time, mut worst, mut notes) = (0.0, 0.0f64, 0);
    let seconds = 40;
    ASKED.set(0);
    for i in 0..seconds * 60 {
        let t = i as f64 / 60.0;
        let mut s = State { radio: [Some(0), Some(1), None, Some(2)][i / 300 % 4], ..State::default() };
        s.car.voice = (i / 240 % 18) as u8;
        (s.car.rpm, s.car.throttle, s.car.kmh, s.car.gear) = (3500.0 + 2500.0 * t.sin(), r.next(), 90.0, (i / 60 % 5) as i8);
        (s.car.horn, s.car.blink, s.car.wipers, s.car.slip) = (i % 100 < 40, i % 40 < 20, 2, 0.6);
        (s.car.hit, s.car.jolt) = (if i % 90 == 0 { 0.8 } else { 0.0 }, r.next() * 2.0);
        (s.air.rain, s.air.snow, s.air.wind, s.air.wet) = (0.8, 0.4, 0.9, 0.7);
        s.air.thunder_in = if i % 200 == 0 { 1.0 } else { 0.0 };
        s.near = sputnik_mixer::Near { river: 0.8, village: 1.0, forest: 0.7 };
        s.other = Some(Other { voice: (i / 50 % 18) as u8, key: (i / 50) as u32, pos: [40.0 * t.sin(), 0.0, 5.0], vel: [20.0, 0.0, 0.0], kmh: 80.0, rpm: 2500.0, horn: i % 70 < 20 });
        let start = std::time::Instant::now();
        m.take(Msg::State(s));
        if i % 25 == 0 {
            m.take(Msg::Ui(Ui::Click));
        }
        m.render(&mut out);
        let took = start.elapsed().as_secs_f64();
        time += took;
        worst = worst.max(took);
        notes = notes.max(m.radio.playing());
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.881));
    }
    let asked = ASKED.get();
    println!("всё сразу: {:.1} % одного ядра, самый долгий кусок 16,7 мс считался {:.2} мс, нот до {notes}, обращений к памяти {asked}", time / seconds as f64 * 100.0, worst * 1000.0);
    assert_eq!(asked, 0);
    assert!(time < seconds as f64 * 0.5);
}

/// Другая частота устройства и любая длина куска: тот же звук по громкости.
#[test]
fn other_rate_and_any_length() {
    let s = quiet();
    let level = |fs: f64, part: usize| {
        let mut m = Mixer::new(bank(), fs);
        let mut out = vec![0.0f32; (fs * 4.0) as usize * 2];
        for x in out.chunks_mut(part) {
            m.update(&State { dt: part as f64 / 2.0 / fs, ..s });
            m.render(x);
        }
        (db(rms(&out[(fs * 2.0) as usize * 2..])), m.bed(Bed::Asphalt).ring.rate.v)
    };
    let (a, b, c) = (level(48000.0, 960), level(44100.0, 882), level(96000.0, 1918));
    println!("холостые: 48 кГц {:.2} дБ, 44,1 кГц {:.2} дБ, 96 кГц {:.2} дБ", a.0, b.0, c.0);
    assert!((a.0 - b.0).abs() < 0.7 && (a.0 - c.0).abs() < 0.7);
}
