//! Замер скорости: клавиша F8 или ключ `--probe`. Игра сама встаёт в несколько мест карты, меряет кадры и время каждого прохода видеокарты и пишет отчёт в zamer.txt рядом с программой.
use crate::{
    Mode,
    camera::Rig,
    drive::{Land, Player},
    light::{Detail, Skies},
    props::Spot,
    ui::{Say, Settings},
};
use bevy::{
    diagnostic::DiagnosticsStore,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems as At,
        occlusion_culling::OcclusionCulling,
        renderer::{RenderAdapterInfo, RenderDevice},
    },
};
use sputnik_core::{
    save::Trees,
    sky::{Env, Weather},
};
use std::{
    collections::BTreeMap,
    fmt::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

pub struct ProbePlugin;
impl Plugin for ProbePlugin {
    fn build(&self, app: &mut App) {
        let wanted = std::env::args().any(|a| a == "--probe");
        app.insert_resource(Probe { wanted, ..default() }).insert_resource(Main(Instant::now(), 0.0)).add_systems(First, begin).add_systems(Last, finish).add_systems(Update, run.after(crate::camera::Shoot));
        let clock = Clock::default();
        app.insert_resource(clock.clone());
        let Some(r) = app.get_sub_app_mut(RenderApp) else { return };
        r.insert_resource(clock).add_systems(
            Render,
            (
                tick::<0>.before(At::ExtractCommands),
                tick::<1>.after(At::PrepareMeshes).before(At::CreateViews),
                tick::<2>.after(At::Specialize).before(At::PrepareViews),
                tick::<3>.after(At::PrepareViews).before(At::Queue),
                tick::<4>.after(At::Queue).before(At::PhaseSort),
                tick::<5>.after(At::PhaseSort).before(At::Prepare),
                tick::<6>.after(At::PrepareResourcesFlush).before(At::PrepareBindGroups),
                tick::<7>.after(At::PrepareBindGroups).before(At::Render),
                tick::<8>.after(At::Render).before(At::Cleanup),
                tick::<9>.after(At::PostCleanup),
            ),
        );
    }
}

/// Отрезки кадра в потоке рисования, по порядку. Первый: поток стоит и ждёт, пока главный отдаст ему новый кадр.
const PARTS: [&str; 10] = ["ждёт главный поток", "сетки", "виды", "кадр окна", "очереди", "сортировка", "буферы", "привязки", "запись и показ", "уборка"];
/// Миллисекунды каждого отрезка в сумме, число кадров и последняя отметка.
#[derive(Resource, Clone, Default)]
struct Clock(Arc<Mutex<Lap>>);
#[derive(Default)]
struct Lap {
    sum: [f64; PARTS.len()],
    frames: u32,
    last: Option<Instant>,
}
/// Отметка в конце отрезка N.
fn tick<const N: usize>(clock: Res<Clock>) {
    let Ok(mut c) = clock.0.lock() else { return };
    let now = Instant::now();
    if let Some(was) = c.last.replace(now) {
        c.sum[N] += (now - was).as_secs_f64() * 1000.0;
    }
    c.frames += u32::from(N + 1 == PARTS.len());
}

/// Сколько занял главный поток в прошлом кадре, мс.
#[derive(Resource)]
struct Main(Instant, f64);
fn begin(mut m: ResMut<Main>) {
    m.0 = Instant::now();
}
fn finish(mut m: ResMut<Main>) {
    m.1 = m.0.elapsed().as_secs_f64() * 1000.0;
}

/// Чего нет в этом замере.
#[derive(Clone, Copy, PartialEq)]
enum Without {
    Nothing,
    Shadows,
    Grass,
    Hiding,
    Trees,
}

/// Место, дорога, метры, час, погода, что выключено.
type Step = (&'static str, &'static str, f64, f64, Weather, Without);
const STEPS: [Step; 11] = [
    ("старт", "trakt", 40.0, 12.0, Weather::Clear, Without::Nothing),
    ("деревня", "trakt", 300.0, 12.0, Weather::Clear, Without::Nothing),
    ("деревня ночью", "trakt", 300.0, 23.0, Weather::Clear, Without::Nothing),
    ("перевал", "pass", 300.0, 12.0, Weather::Clear, Without::Nothing),
    ("лесная дорога", "les", 500.0, 12.0, Weather::Clear, Without::Nothing),
    ("лес в дождь", "trakt", 2300.0, 12.0, Weather::Rain, Without::Nothing),
    ("лес", "trakt", 2300.0, 12.0, Weather::Clear, Without::Nothing),
    ("лес, без теней", "trakt", 2300.0, 12.0, Weather::Clear, Without::Shadows),
    ("лес, без травы", "trakt", 2300.0, 12.0, Weather::Clear, Without::Grass),
    ("лес, без отсечения закрытого", "trakt", 2300.0, 12.0, Weather::Clear, Without::Hiding),
    ("лес, самые лёгкие деревья", "trakt", 2300.0, 12.0, Weather::Clear, Without::Trees),
];
/// Секунд на то, чтобы всё устоялось, и на сам замер.
const REST: f64 = 2.0;
const LONG: f64 = 3.0;

#[derive(Resource, Default)]
struct Probe {
    wanted: bool,
    /// Номер места и секунды в нём.
    at: Option<(usize, f64)>,
    frames: Vec<f64>,
    main: f64,
    /// Проход: сумма мс и число кадров, отдельно видеокарта и процессор.
    spans: BTreeMap<String, [(f64, u32); 2]>,
    text: String,
    /// Что было до замера: дорога, метры, направление, небо, настройки.
    was: Option<(usize, f64, f64, Env, Trees)>,
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mode: Res<Mode>,
    land: Res<Land>,
    store: Res<DiagnosticsStore>,
    (card, device, main, windows): (Option<Res<RenderAdapterInfo>>, Option<Res<RenderDevice>>, Res<Main>, Query<&Window>),
    (mut p, mut pl, mut skies, mut rig): (ResMut<Probe>, ResMut<Player>, ResMut<Skies>, ResMut<Rig>),
    (mut settings, mut detail): (ResMut<Settings>, ResMut<Detail>),
    (clock, here): (Res<Clock>, Query<(), With<Spot>>),
    mut suns: Query<&mut DirectionalLight>,
    eye: Single<Entity, With<Camera3d>>,
    mut say: MessageWriter<Say>,
    mut exit: MessageWriter<AppExit>,
) {
    let p = &mut *p;
    // первые секунды после запуска собираются шейдеры
    let start = keys.just_pressed(KeyCode::F8) || (p.wanted && time.elapsed_secs() > 8.0);
    let mut go = None;
    match p.at {
        None if start && *mode == Mode::Drive => {
            p.wanted = false;
            let (f, q) = (pl.car.f, pl.car.p);
            let (r, m) = land.map.nearest(q.x, q.z);
            let a = land.map.at(r, m, 0.0);
            p.was = Some((r, m, if f.x * a.tx + f.z * a.tz >= 0.0 { 1.0 } else { -1.0 }, skies.sky.env.clone(), settings.trees));
            p.text.clear();
            let (w, h) = windows.iter().next().map_or((0, 0), |w| (w.physical_width(), w.physical_height()));
            let name = card.map_or("?".into(), |c| format!("{} ({:?}, {})", c.name, c.backend, c.driver_info));
            let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
            let s = &settings.0;
            let _ = writeln!(p.text, "ЗАМЕР СПУТНИК 2004 НА BEVY, сборка {}\n{name}, окно {w}×{h}, ядер {cores}\nграфика {}, деревья {}, трава {}, дальняя трава {}\n", env!("CARGO_PKG_VERSION"), s.quality.label(), s.trees.label(), s.grass.label(), if s.vista { "да" } else { "нет" });
            go = Some(0);
        }
        None => return,
        Some(_) if keys.just_pressed(KeyCode::Escape) || *mode != Mode::Drive => {
            say.write(Say("Замер прерван".into()));
            go = Some(STEPS.len());
        }
        Some((i, t)) => {
            let t = t + time.delta_secs_f64();
            p.at = Some((i, t));
            if t <= REST
                && let Ok(mut c) = clock.0.lock()
            {
                (c.sum, c.frames) = default();
            }
            if t > REST {
                p.frames.push(time.delta_secs_f64() * 1000.0);
                p.main += main.1;
                for d in store.iter() {
                    let path = d.path().as_str();
                    let Some((name, kind)) = path.strip_prefix("render/").and_then(|s| [("/elapsed_gpu", 0), ("/elapsed_cpu", 1)].iter().find_map(|(e, k)| s.strip_suffix(e).map(|n| (n, *k)))) else { continue };
                    if let Some(v) = d.value() {
                        let q = &mut p.spans.entry(name.into()).or_default()[kind];
                        *q = (q.0 + v, q.1 + 1);
                    }
                }
            }
            if t > REST + LONG {
                report(p, STEPS[i].0);
                if let Ok(c) = clock.0.lock() {
                    let list: Vec<String> = PARTS.iter().zip(c.sum).map(|(n, v)| format!("{n} {:.2}", v / c.frames.max(1) as f64)).collect();
                    let _ = writeln!(p.text, "  поток рисования, мс: {}", list.join(", "));
                }
                let _ = writeln!(p.text, "  предметов вокруг, сущностей: {}", here.iter().count());
                if let Some(mb) = device.as_deref().and_then(memory) {
                    let _ = writeln!(p.text, "  видеопамять, МБ: {mb}");
                }
                go = Some(i + 1);
            }
        }
    }
    let Some(i) = go else {
        // небо сменилось одним кадром
        skies.sky.fast = false;
        return;
    };
    // прежнее место возвращает то, что оно выключало
    let old = p.at.map(|(i, _)| STEPS[i].5);
    let (was_road, was_m, was_dir, env, trees) = p.was.clone().unwrap();
    match old {
        Some(Without::Shadows) => suns.iter_mut().for_each(|mut s| s.shadow_maps_enabled = true),
        Some(Without::Grass) => settings.set_changed(),
        Some(Without::Hiding) => _ = commands.entity(*eye).insert(OcclusionCulling),
        Some(Without::Trees) => settings.trees = trees,
        _ => {}
    }
    (p.frames, p.main, p.spans) = (Vec::new(), 0.0, BTreeMap::new());
    let place = |pl: &mut Player, r: usize, m: f64, dir: f64| {
        pl.car.place(&land.map, r, m, land.map.roads[r].kind.lane * dir, dir);
        pl.snap();
    };
    rig.snap = true;
    skies.sky.fast = true;
    if let Some((name, road, m, hour, weather, without)) = STEPS.get(i) {
        p.at = Some((i, 0.0));
        say.write(Say(format!("Замер {} из {}: {name}. Esc прервёт", i + 1, STEPS.len())));
        info!("замер {} из {}: {name}", i + 1, STEPS.len());
        let r = land.map.road_id(road).unwrap_or(0);
        place(&mut pl, r, *m, 1.0);
        let e = &mut skies.sky.env;
        (e.time, e.weather, e.auto, e.wet, e.snow_cover) = (*hour, *weather, false, 0.0, 0.0);
        match without {
            Without::Shadows => suns.iter_mut().for_each(|mut s| s.shadow_maps_enabled = false),
            Without::Grass => detail.grass = 0.0,
            Without::Hiding => _ = commands.entity(*eye).remove::<OcclusionCulling>(),
            Without::Trees => settings.trees = Trees::Extra,
            Without::Nothing => {}
        }
        return;
    }
    // всё измерено или прервано
    let whole = p.at.is_some_and(|(i, t)| i + 1 == STEPS.len() && t > REST + LONG);
    p.at = None;
    place(&mut pl, was_road, was_m, was_dir);
    let e = &mut skies.sky.env;
    (e.time, e.weather, e.auto, e.wet, e.snow_cover) = (env.time, env.weather, env.auto, env.wet, env.snow_cover);
    if whole {
        say.write(Say(match write(&p.text) {
            Some(f) => format!("Замер записан: {}", f.display()),
            None => "Замер не записался: нет места или прав".into(),
        }));
        // проверка на сервере: измерили и вышли
        if std::env::args().any(|a| a == "--quit") {
            exit.write(AppExit::Success);
        }
    }
}

/// Сколько видеопамяти занято, МБ. Знают это только Vulkan и DirectX 12.
pub fn memory(d: &RenderDevice) -> Option<u64> {
    d.wgpu_device().generate_allocator_report().map(|r| r.total_allocated_bytes >> 20)
}

/// Строки одного места.
fn report(p: &mut Probe, name: &str) {
    let n = p.frames.len().max(1) as f64;
    let mean = p.frames.iter().sum::<f64>() / n;
    p.frames.sort_by(|a, b| b.total_cmp(a));
    let few = (p.frames.len() / 100).max(1);
    let slow = p.frames.iter().take(few).sum::<f64>() / few as f64;
    let _ = writeln!(p.text, "{name}: {:.0} к/с, кадр {mean:.2} мс, худший 1% {slow:.2} мс, главный поток {:.2} мс", 1000.0 / mean.max(1e-6), p.main / n);
    for (k, title) in ["видеокарта", "процессор"].iter().enumerate() {
        let mut l: Vec<(f64, &str)> = p.spans.iter().filter(|(_, s)| s[k].1 > 0).map(|(name, s)| (s[k].0 / s[k].1 as f64, name.as_str())).filter(|q| q.0 >= 0.02).collect();
        l.sort_by(|a, b| b.0.total_cmp(&a.0));
        let list: Vec<String> = l.iter().take(14).map(|(v, n)| format!("{n} {v:.2}")).collect();
        let _ = writeln!(p.text, "  {title}, мс: {}", if list.is_empty() { "нет данных".into() } else { list.join(", ") });
    }
}

/// Рядом с программой, а если туда нельзя, к сохранениям.
fn write(text: &str) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("zamer.txt")));
    let kept = sputnik_core::save::file().map(|f| f.with_file_name("zamer.txt"));
    // с меткой, чтобы Блокнот узнал кодировку
    let text = format!("\u{feff}{}", text.replace('\n', "\r\n"));
    [beside, kept].into_iter().flatten().find(|f| {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(f, &text).is_ok()
    })
}
