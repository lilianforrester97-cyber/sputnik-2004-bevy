//! Ровная земля под моделями: готовая карта с новыми площадками та же, что построенная заново браузерной игрой. Эталон снят tools/export/pads.mjs.
use serde_json::Value;
use sputnik_core::{
    data::Layout,
    editor::{Desk, Site},
    edits::{Karta, Laid, World, apply},
    lawn::Bans,
    map::Map,
    models::Models,
    relief::{Tile, Vertex},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::PathBuf,
};

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}
fn read(p: &str) -> Value {
    serde_json::from_slice(&fs::read(assets().join(p)).unwrap()).unwrap()
}
fn golden() -> Value {
    read("../crates/core/tests/golden/pads.json")
}
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}
fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Запуск игры с такими правками.
fn run(models: &Models, k: &Karta) -> (Map, World, Laid) {
    let mut map = Map::load(&assets()).unwrap();
    let fixed = serde_json::from_value(read("world/fixed.json")).unwrap();
    let mut w = World { layout: Layout::load(&assets()).unwrap(), about: read("world/world.json"), bans: Bans::default(), fixed };
    let laid = apply(&mut map, models, &mut w, k);
    (map, w, laid)
}

/// Плитки `terrain.glb` теми же массивами, что читает игра.
fn terrain() -> Vec<Tile> {
    let file = fs::read(assets().join("world/terrain.glb")).unwrap();
    let len = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
    let head: Value = serde_json::from_slice(&file[20..20 + len]).unwrap();
    let bytes = |a: &Value| {
        let v = &head["bufferViews"][head["accessors"][a.as_u64().unwrap() as usize]["bufferView"].as_u64().unwrap() as usize];
        let (at, len) = (28 + len + v["byteOffset"].as_u64().unwrap_or(0) as usize, v["byteLength"].as_u64().unwrap() as usize);
        &file[at..at + len]
    };
    let one = |m: &Value| {
        let p = &m["primitives"][0];
        let four = |k: &str| bytes(&p["attributes"][k]).as_chunks::<4>().0;
        let wide = head["accessors"][p["indices"].as_u64().unwrap() as usize]["componentType"] == 5125;
        let raw = bytes(&p["indices"]);
        Tile {
            pos: bytes(&p["attributes"]["POSITION"]).as_chunks::<12>().0.iter().map(|b| std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))).collect(),
            color: four("COLOR_0").to_vec(),
            ax: four("_AX").to_vec(),
            an: four("_AN").iter().map(|b| b.map(|v| v as i8)).collect(),
            index: if wide { raw.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect() } else { raw.as_chunks::<2>().0.iter().map(|b| u32::from(u16::from_le_bytes(*b))).collect() },
        }
    };
    list(&head["meshes"]).iter().map(one).collect()
}

/// Рёбра, у которых не ровно два треугольника. Края всей карты не в счёт.
fn holes(tiles: &[Tile]) -> usize {
    let mut edges: HashMap<[(i32, i32); 2], i32> = HashMap::new();
    for t in tiles {
        for f in t.index.as_chunks::<3>().0 {
            let p = f.map(|i| (t.pos[i as usize][0] as i32, t.pos[i as usize][2] as i32));
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                *edges.entry([a.min(b), a.max(b)]).or_default() += 1;
            }
        }
    }
    edges.iter().filter(|([a, b], k)| **k != 2 && !(a.0 == b.0 && a.0.abs() == 4096) && !(a.1 == b.1 && a.1.abs() == 4096)).count()
}

/// Насколько далеки байты двух вершин.
fn apart(a: &Vertex, b: &Vertex) -> i32 {
    let u = a.color.iter().chain(&a.ax).zip(b.color.iter().chain(&b.ax)).map(|(a, b)| i32::from(*a) - i32::from(*b));
    u.chain(a.an.iter().zip(&b.an).map(|(a, b)| i32::from(*a) - i32::from(*b))).map(i32::abs).max().unwrap()
}
fn vertex(t: &Tile, i: usize) -> Vertex {
    Vertex { pos: t.pos[i], color: t.color[i], ax: t.ax[i], an: t.an[i] }
}

/// Краска и нормали считаются так же, как в выгруженной сетке: новые вершины от старых не отличить.
#[test]
fn vertices_match_the_baked_terrain() {
    let map = Map::load(&assets()).unwrap();
    let (mut count, mut off, mut worst, mut high) = (0, 0, 0, 0.0f32);
    for t in terrain() {
        for i in (0..t.pos.len()).step_by(23) {
            let (game, ours) = (vertex(&t, i), map.vertex(t.pos[i][0].into(), t.pos[i][2].into()));
            let d = apart(&ours, &game);
            (count, off, worst) = (count + 1, off + i32::from(d > 0), worst.max(d));
            high = high.max((ours.pos[1] - game.pos[1]).abs());
            assert!(d <= 2, "{:?}: у нас {ours:?}, в игре {game:?}", t.pos[i]);
        }
    }
    println!("вершин {count}, байты отличаются у {off}, не больше чем на {worst}, высота на {high:e}");
    assert!(count > 10_000 && off * 200 < count && high < 1e-3);
}

#[test]
fn same_ground_as_the_game() {
    let (g, models) = (golden(), Models::load(&assets()).unwrap());
    let karta = Karta::parse(g["karta"].to_string().as_bytes()).unwrap().0;
    let plain = Map::load(&assets()).unwrap();
    let start = std::time::Instant::now();
    let (map, w, laid) = run(&models, &karta);
    println!("запуск с новыми площадками за {:.2} с", start.elapsed().as_secs_f32());
    assert_eq!((laid.found, laid.lost, laid.twice, map.pads.len()), (3, 0, 0, plain.pads.len() + 1));

    /* высоты: четыре новых места и три, где площадки владельца больше нет */
    let mut lifted = 0.0f64;
    for (k, l) in list(&g["points"]).iter().enumerate() {
        let mut worst = [0.0f64; 3];
        for p in list(l) {
            let (x, z) = (n(&p[0]), n(&p[1]));
            let d = map.drive(x, z);
            for (w, (a, b)) in worst.iter_mut().zip([(map.ground(x, z), &p[2]), (map.mesh(x, z), &p[3]), (d.h, &p[4])]) {
                *w = w.max((a - n(b)).abs());
            }
            assert_eq!(format!("{:?}", d.surface).to_lowercase(), p[5].as_str().unwrap(), "{x} {z}");
            lifted = lifted.max((map.ground(x, z) - plain.ground(x, z)).abs());
        }
        println!("место {k}: земля {:.1e}, сетка {:.1e}, под колесом {:.1e}", worst[0], worst[1], worst[2]);
        assert!(worst.iter().all(|w| *w < 1e-3));
    }
    assert!(lifted > 1.0, "площадки почти ничего не изменили: {lifted}");

    /* клетки рельефа */
    let b = n(&g["box"]);
    let mut ours = HashSet::new();
    for p in list(&g["fresh"]).iter().chain(list(&g["gone"])) {
        ours.extend(map.grid([n(&p[0]) - b, n(&p[1]) - b], [n(&p[0]) + b, n(&p[1]) + b]));
    }
    let game: HashSet<_> = list(&g["cells"]).iter().map(|c| ((n(&c[0]) as i32, n(&c[1]) as i32, n(&c[2]) as i32), n(&c[3]) as u8)).collect();
    println!("клеток {}, в игре {}, новых {}", ours.len(), game.len(), laid.relief.new.len());
    assert_eq!((ours.difference(&game).count(), game.difference(&ours).count()), (0, 0));
    assert_eq!(map.grid([-5e3; 2], [5e3; 2]).len(), n(&g["leaves"]) as usize);

    /* предметы */
    let mut there: BTreeMap<(String, i64, i64), f64> = BTreeMap::new();
    let key = |id: &str, x: f64, z: f64| (id.to_string(), (x * 100.0).round() as i64, (z * 100.0).round() as i64);
    for k in &w.layout.kinds {
        for p in w.layout.places(k) {
            there.insert(key(&k.id, p.pos[0].into(), p.pos[2].into()), p.pos[1].into());
        }
    }
    let base = Layout::load(&assets()).unwrap();
    let old: HashMap<_, f64> = base.kinds.iter().flat_map(|k| base.places(k).map(move |p| (k, p))).map(|(k, p)| (key(&k.id, p.pos[0].into(), p.pos[2].into()), p.pos[1].into())).collect();
    let (mut worst, mut moved) = ((0.0f64, String::new()), [0; 2]);
    // деревья и камни генератора за землёй не идут: так в игре
    let (mut hang, mut far) = (0, 0.0f64);
    for t in list(&g["things"]) {
        let (id, x, z, y) = (t[0].as_str().unwrap(), n(&t[1]), n(&t[2]), n(&t[3]));
        // место без пятёрки на краю сантиметра
        let near = |a: f64, b: f64| there.get(&key(id, x + a, z + b)).copied();
        let ours = near(0.0, 0.0).or_else(|| [(1e-3, 0.0), (-1e-3, 0.0), (0.0, 1e-3), (0.0, -1e-3)].into_iter().find_map(|(a, b)| near(a, b))).unwrap_or_else(|| panic!("нет {id} {x} {z}"));
        if (ours - y).abs() > worst.0 {
            worst = ((ours - y).abs(), format!("{t}, у нас {ours}"));
        }
        if old.get(&key(id, x, z)).is_some_and(|o| (o - y).abs() > 0.01) {
            moved[usize::from(t[4] == 1)] += 1;
        }
        let gap = (map.ground(x, z) - plain.ground(x, z)).abs();
        if t[4] == 0 && gap > 0.3 {
            (hang, far) = (hang + 1, far.max(gap));
        }
    }
    println!("предметов рядом {}, подвинулись по высоте {} и у владельца {}, худший {worst:?}", list(&g["things"]).len(), moved[0], moved[1]);
    println!("предметов карты, под которыми земля ушла больше чем на 0,3 м: {hang}, самое большее на {far:.1} м");
    assert!(worst.0 < 2e-3 && moved[1] > 0, "{worst:?}");

    /* сетка */
    let mut tiles = terrain();
    let before = tiles.clone();
    assert_eq!(holes(&tiles), 0, "дыры уже в выгруженной сетке");
    let changed: Vec<bool> = tiles.iter_mut().map(|t| laid.relief.patch(&map, t)).collect();
    assert_eq!(holes(&tiles), 0, "дыры после замены");
    for ((a, b), c) in tiles.iter().zip(&before).zip(&changed) {
        assert!(*c || a == b);
    }
    println!("плиток {}, заменено {}", tiles.len(), changed.iter().filter(|c| **c).count());
    assert!(changed.iter().filter(|c| **c).count() < 20);
    let game: Vec<Vec<f64>> = list(&g["verts"]).iter().map(|v| list(v).iter().map(n).collect()).collect();
    let mut verts: HashMap<(i32, i32), Vertex> = HashMap::new();
    let mut faces: HashSet<[(i32, i32); 3]> = HashSet::new();
    let turned = |mut f: [(i32, i32); 3]| {
        // тот же треугольник с того же угла, обход сохраняется
        let i = (0..3).min_by_key(|i| f[*i]).unwrap();
        f.rotate_left(i);
        f
    };
    for t in &tiles {
        for i in 0..t.pos.len() {
            let (at, v) = ((t.pos[i][0] as i32, t.pos[i][2] as i32), vertex(t, i));
            if let Some(o) = verts.insert(at, v) {
                assert!((o.pos[1] - v.pos[1]).abs() < 1e-6 && apart(&o, &v) <= 1, "у соседних плиток разные вершины в {at:?}");
            }
        }
        faces.extend(t.index.as_chunks::<3>().0.iter().map(|f| turned(f.map(|i| (t.pos[i as usize][0] as i32, t.pos[i as usize][2] as i32)))));
    }
    let mut tone = [0; 3];
    for v in &game {
        let [cr, cg, cb, a, b, c, d] = [3, 4, 5, 6, 7, 8, 9].map(|i| v[i] as u8);
        let game = Vertex { pos: [v[0], v[1], v[2]].map(|v| v as f32), color: [cr, cg, cb, 255], ax: [a, b, c, d], an: [10, 11, 12, 13].map(|i| v[i] as i8) };
        let ours = verts.get(&(v[0] as i32, v[2] as i32)).unwrap_or_else(|| panic!("нет вершины {v:?}"));
        assert!((ours.pos[1] - game.pos[1]).abs() < 1e-3 && apart(ours, &game) <= 2, "у нас {ours:?}, в игре {game:?}");
        assert!((f64::from(ours.pos[1]) - map.ground(v[0], v[2])).abs() < 1e-3);
        tone[apart(ours, &game) as usize] += 1;
    }
    for f in list(&g["tris"]) {
        let f: Vec<(i32, i32)> = list(f).iter().map(|i| &game[i.as_u64().unwrap() as usize]).map(|v| (v[0] as i32, v[2] as i32)).collect();
        assert!(faces.contains(&turned([f[0], f[1], f[2]])), "нет треугольника {f:?}");
    }
    println!("вершин {}: байт в байт {}, на единицу {}, на две {}; треугольников {}", game.len(), tone[0], tone[1], tone[2], list(&g["tris"]).len());
}

/// Правки без ровной земли ничего в рельефе и высотах не меняют. Галочка и отказ от неё доживают до следующего запуска.
#[test]
fn nothing_moves_without_pads() {
    let models = Models::load(&assets()).unwrap();
    let plain = Map::load(&assets()).unwrap();
    let start = Layout::load(&assets()).unwrap();
    let find = |l: &Layout, id: &str, x: f64| l.kinds.iter().filter(|k| k.id == id).flat_map(|k| k.start..k.start + k.count).find(|i| (l.place(*i).pos[0] as f64 - x).abs() < 0.02).unwrap() as u32;

    // повернуть дом с площадкой владельца и сдвинуть чужое дерево: земля прежняя
    let (map, w, laid) = run(&models, &Karta::default());
    let mut d = Desk::new(Karta::default(), laid);
    let site = Site { map: &map, layout: &w.layout, models: &models };
    let house = d.lift(site, find(&w.layout, "house_veranda", 543.519));
    let ges = d.lift(site, find(&w.layout, "ges", -1238.0));
    let tree = d.lift(site, w.layout.kinds.iter().find(|k| k.id == "spruce").unwrap().start as u32);
    assert!(d.recs[house].now.pad, "у дома владельца галочка стоит");
    assert!(!d.recs[ges].now.pad && !d.recs[tree].now.pad, "площадка самой карты галочкой не управляется");
    d.pick(vec![house]);
    d.begin();
    d.turn(site, 0.4, 1.0);
    d.end();
    d.pick(vec![tree]);
    d.begin();
    d.carry(site, 1.0, 0.0);
    d.end();
    let k = d.karta(Vec::new(), Vec::new());
    assert_eq!(k.items.iter().map(|q| q.pad).collect::<Vec<_>>(), [Some(true), None]);
    let (map, w, laid) = run(&models, &k);
    assert!(laid.relief.is_empty() && map.pads.len() == plain.pads.len());
    assert_eq!(map.grid([-5e3; 2], [5e3; 2]), plain.grid([-5e3; 2], [5e3; 2]));
    let differ = (0..start.len()).filter(|i| start.place(*i) != w.layout.place(*i)).count();
    assert!(start.len() == w.layout.len() && differ == 2, "сдвинулось {differ}");
    let mut tiles = terrain();
    assert!(tiles.iter_mut().all(|t| !laid.relief.patch(&map, t)));

    // отказ от площадки владельца и новая под чужой моделью
    let mut d = Desk::new(k, laid);
    let site = Site { map: &map, layout: &w.layout, models: &models };
    let house = d.lift(site, find(&w.layout, "house_veranda", 543.519));
    assert!(d.recs[house].now.pad);
    let shed = d.lift(site, w.layout.kinds.iter().find(|k| k.id == "shed").unwrap().start as u32);
    for (i, on) in [(house, false), (shed, true)] {
        d.pick(vec![i]);
        d.begin();
        d.set(site, i, |o| o.pad = on);
        d.end();
    }
    let k = Karta::parse(d.karta(Vec::new(), Vec::new()).text().as_bytes()).unwrap().0;
    let pad = |id: &str| k.items.iter().find(|q| q.id == id).unwrap().pad;
    assert_eq!((pad("house_veranda"), pad("shed")), (Some(false), Some(true)));
    let (map, w, laid) = run(&models, &k);
    assert!(!laid.relief.is_empty() && map.pads.len() == plain.pads.len());
    let mut d = Desk::new(k, laid);
    let site = Site { map: &map, layout: &w.layout, models: &models };
    let house = d.lift(site, find(&w.layout, "house_veranda", 543.519));
    assert!(!d.recs[house].now.pad, "отказ запомнился");
}

/// Деление сетки с прежними площадками даёт ровно `leaves.bin`.
#[test]
fn the_grid_is_divided_as_baked() {
    let plain = Map::load(&assets()).unwrap();
    let mut map = Map::load(&assets()).unwrap();
    // площадка на дне моря гор: за краем карты она ничего не меняет, а сетка делится заново вся
    let far = sputnik_core::map::Pad { x: 9e3, z: 9e3, y: 0.0, r: 1.0, w: 1.0, f: Some(4.0) };
    let start = std::time::Instant::now();
    let relief = map.flatten(&[], vec![far]);
    let (ours, game) = (map.grid([-5e3; 2], [5e3; 2]), plain.grid([-5e3; 2], [5e3; 2]));
    println!("клеток {}, за {:.2} с", ours.len(), start.elapsed().as_secs_f32());
    assert!(ours == game && relief.new.is_empty());
}
