//! Рисование без Bevy: числа проверяются здесь, а сами картинки ложатся в target/tmp, чтобы посмотреть глазами.
use sputnik_core::{data::Layout, map::Map};
use sputnik_draw::{
    Canvas, Face, Ink,
    canvas::{Align, Letter},
    chart::{self, Chart},
    dash::{self, Dash, Panel},
    glass, hex, rgba, sun, world,
};
use std::path::{Path, PathBuf};

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}
fn face() -> Option<Face> {
    Face::new(std::fs::read(assets().join("fonts/RobotoCondensed.ttf")).ok()?)
}

/// PNG без сжатия.
fn save(name: &str, c: &Canvas, back: Option<Ink>) {
    let mut c = c.clone();
    if let Some(b) = back {
        let mut under = Canvas::new(c.w, c.h);
        under.flood(b);
        for (p, u) in c.px.iter_mut().zip(&under.px) {
            let k = 255 - p[3] as u32;
            for i in 0..4 {
                p[i] = (p[i] as u32 + (u[i] as u32 * k + 127) / 255).min(255) as u8;
            }
        }
    }
    let crc = |b: &[u8]| !b.iter().fold(!0u32, |a, v| (0..8).fold(a ^ *v as u32, |a, _| if a & 1 != 0 { a >> 1 ^ 0xEDB8_8320 } else { a >> 1 }));
    let mut raw = Vec::new();
    for row in c.px.chunks(c.w as usize) {
        raw.push(0);
        raw.extend(row.iter().flatten());
    }
    let mut z = vec![0x78, 1];
    let n = raw.chunks(65535).count();
    for (i, b) in raw.chunks(65535).enumerate() {
        z.push(u8::from(i + 1 == n));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| ((a + *v as u32) % 65521, (b + (a + *v as u32) % 65521) % 65521));
    z.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [&c.w.to_be_bytes()[..], &c.h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    for (k, d) in [(b"IHDR", &head), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        out.extend((d.len() as u32).to_be_bytes());
        let body = [&k[..], d].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&to, out).unwrap();
    println!("{}", to.display());
}

fn at(c: &Canvas, x: f32, y: f32) -> [u8; 4] {
    c.px[y as usize * c.w as usize + x as usize]
}

#[test]
fn glass_matches_browser() {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055f32).powf(2.4) };
    let back = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    // подложка меню над чёрным, серым и белым: браузер и линейное смешивание с поправкой
    for (d, limit) in [(0.0, 0.004), (0.5, 0.03), (1.0, 0.004)] {
        let g = glass(rgba(20.0, 17.0, 24.0, 0.80));
        let want = 20.0 / 255.0 * 0.80 + d * 0.20;
        let got = back(g[0] * g[3] + lin(d) * (1.0 - g[3]));
        assert!((want - got).abs() < limit, "фон {d}: в браузере {want}, здесь {got}");
    }
    assert_eq!(glass(rgba(1.0, 2.0, 3.0, 0.0)), [0.0; 4]);
    assert!((glass(hex(0xffffff))[0] - 1.0).abs() < 1e-5);
}

#[test]
fn dash_needles() {
    let Some(f) = face() else { return println!("нет шрифта, пропущено") };
    assert!(f.has('Ё') && f.has('щ') && f.has('×'));
    let mut p = Panel::new(904, 452, 2.0);
    let day = Dash { speed: 120.0, rpm: 3500.0, fuel: 0.72, km: 214306.4, gear: 4, auto: true, lights: 1, hand: true, left: true, ..Default::default() };
    let c = p.draw(&f, &day);
    save("dash-day.png", &c, Some(hex(0x8a9a7a)));
    // на 120 км/ч и 3500 об/мин стрелки стоят ровно вверх
    for x in [339.0, 113.0] {
        let q = at(&c, x * 2.0, 50.0 * 2.0);
        assert!(q[0] > 200 && q[1] < 100, "стрелка у {x}: {q:?}");
    }
    let night = Dash { speed: 240.0, rpm: 6900.0, fuel: 0.05, night: 1.0, gear: 0, lights: 2, right: true, ..day };
    save("dash-night.png", &p.draw(&f, &night), Some(hex(0x101418)));
    assert_eq!(day.key(), Dash { speed: 120.05, ..day }.key());
    assert_ne!(day.key(), Dash { speed: 121.0, ..day }.key());
}

#[test]
fn sun_and_ink() {
    let Some(f) = face() else { return };
    assert_eq!(sun::clock(7.2), "07:12");
    assert_eq!(sun::clock(23.99), "23:59");
    assert_eq!(sun::clock(24.0), "00:00");
    assert_eq!((sun::hour(0.5), sun::hour(1.0), sun::hour(-1.0)), (12.0, 23.99, 0.0));
    assert_eq!((sun::nudge(7.2, 1.0), sun::nudge(23.99, 1.0), sun::nudge(0.0, -1.0), sun::nudge(23.99, -1.0)), (7.5, 23.99, 0.0, 23.75));
    assert!((sun::height(12.5) - 28.0).abs() < 1e-3 && (sun::height(6.5) - 62.0).abs() < 1e-3);
    let (w, h) = ((sun::W + sun::PAD * 2.0) as u32, sun::H as u32);
    let mut all = Canvas::new(w, h * 2);
    for (i, (t, ring)) in [(7.2, true), (24.0, false)].into_iter().enumerate() {
        let c = sun::draw(w, h, 1.0, t, ring, &f);
        let n = c.px.len();
        all.px[i * n..(i + 1) * n].copy_from_slice(&c.px);
    }
    save("sun.png", &all, Some(hex(0x2a2730)));
    let mut c = Canvas::new(700, 90);
    let l = Letter { px: 23.0, weight: 400.0, slant: false, ink: hex(0xf6efe6), halo: Some((4.5, rgba(20.0, 17.0, 24.0, 0.78))), align: Align::Left };
    c.text(&f, "07:12  Ясно. Ёлка 0123. Чемальский тракт", 10.0, 25.0, l);
    c.text(&f, "Нажмите R, чтобы вернуться на дорогу", 10.0, 62.0, Letter { weight: 300.0, px: 34.0, ..l });
    save("ink.png", &c, Some(hex(0x8aa0b0)));
}

#[test]
fn maps() {
    let Some(f) = face() else { return };
    let a = assets();
    let map = Map::load(&a).unwrap();
    let places = world::places(&a, &map).unwrap();
    assert!(places.len() > 30, "мест {}", places.len());
    let layout = Layout::load(&a).unwrap();
    let mut woods = world::Woods::default();
    for k in layout.kinds.iter().filter(|k| k.cls == "tree") {
        layout.places(k).for_each(|p| woods.add(p.pos[0] as f64, p.pos[2] as f64));
    }
    let s = world::Scale::new(1920, 1080);
    assert!((s.k - 0.48649).abs() < 1e-5 && s.ox == 960.0 && (s.oz - 549.73).abs() < 0.01 && s.u == 1.0);
    // щелчок по кафе попадает в кафе, мимо всего не попадает никуда
    let cafe = places.iter().find(|p| p.kind == "cafe").unwrap();
    let [x, y] = s.at(cafe.x, cafe.z);
    assert_eq!(s.pick(&places, x as f64 + 5.0, y as f64 - 5.0).unwrap().name, cafe.name);
    assert!(s.pick(&places, 1.0, 1.0).is_none());

    let t = std::time::Instant::now();
    let mut c = world::draw(1920, 1080, &map, &places, &woods, &f);
    println!("большая карта: {:?}", t.elapsed());
    world::dot(&mut c, &s, [0.0, 0.0], hex(0xf6efe6));
    world::arrow(&mut c, &s, [100.0, -150.0], [1.0, 0.3], hex(0x2f7bff));
    save("world.png", &c, None);
    assert!(c.px.iter().all(|p| p[3] == 255));

    let t = std::time::Instant::now();
    let (w, h) = ((chart::W * 2.0) as u32, (chart::H * 2.0) as u32);
    let chart = Chart::new(&map, &places, w, h, 2.0);
    println!("вся местность для окошка: {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let c = chart.around([-348.0, -199.0], [1.0, -0.1], Some([-250.0, -190.0]));
    println!("окошко: {:?}", t.elapsed());
    save("chart.png", &c, Some(hex(0x8a9a7a)));
    let me = at(&c, w as f32 / 2.0 + 4.0, h as f32 / 2.0);
    assert!(me[2] > 200, "в середине своя машина: {me:?}");
    assert_eq!(at(&c, 0.0, 0.0)[3], 0);
    let t = std::time::Instant::now();
    let _ = c.texture();
    println!("в текстуру: {:?}, приборы {}x{}", t.elapsed(), dash::W, dash::H);
}
