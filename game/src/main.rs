//! «Спутник 2004» на Bevy: сборка приложения. Физика и карта лежат в sputnik_core, здесь то, что видно и чем управляют.
//!
//! cargo run -p sputnik -- [--radius 4000] [--assets папка] [--size 1280x720] [--novsync] [--shot кадр.png] [--place trakt:2300] [--drive 6] [--view far]
//! radius: сколько метров вокруг старта заселять предметами; shot: снять кадр и выйти.
mod audio;
mod blades;
mod camera;
mod canvas;
mod car;
mod cards;
mod dome;
mod drive;
mod edit;
mod far;
mod fx;
mod glb;
mod fauna;
mod fleet;
mod light;
mod link;
mod look;
mod post;
mod probe;
mod props;
mod ui;

use bevy::{
    camera::visibility::NoCpuCulling,
    core_pipeline::prepass::DepthPrepass,
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    light::DirectionalLightShadowMap,
    prelude::*,
    render::{
        occlusion_culling::OcclusionCulling,
        render_resource::TextureUsages,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
    window::PresentMode,
};
use sputnik_core::{
    data::Layout,
    lawn::Bans,
    map::Map,
    models::Models,
    relief::Relief,
    road::{OnRoad, Road},
};
use std::path::PathBuf;

const HELP: &str = "WASD: езда, пробел: ручник, C: камера, R: на дорогу, T: время, G: погода, L: фары, I: полёт, M: карта, Enter: пересесть, B: прицеп, Esc: меню";

/// Чем занят игрок.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Главное меню: камера летит вдоль тракта.
    Menu,
    #[default]
    Drive,
    /// Мир стоит.
    Pause,
    /// Большая карта, мир стоит.
    Map,
    /// Фоторежим: машина и время суток стоят, погода идёт.
    Photo,
    /// Свободный полёт.
    Fly,
    /// Редактор карты: полёт с панелью, машины, звери и время суток стоят.
    Edit,
}

#[derive(Resource)]
pub struct Baked {
    pub assets: PathBuf,
    pub layout: Layout,
    pub start: OnRoad,
    pub radius: f32,
    /// `world.json` с наложенными правками карты: препятствия, лампы, дым, места, машины, стада.
    pub about: serde_json::Value,
    /// Где не растёт трава.
    pub bans: Bans,
    /// Что поменялось в сетке рельефа под ровной землёй.
    pub relief: Relief,
    pub models: Models,
}

/// Значение ключа командной строки: `--radius 900`.
pub fn option(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}

fn main() {
    // рядом с программой, в текущей папке или в исходниках
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("assets")));
    let places = [beside, Some("assets".into()), Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets"))];
    let found = places.into_iter().flatten().find(|p| p.join("world/layout.json").exists());
    let assets = option("--assets").map(PathBuf::from).or(found).unwrap_or("assets".into());
    // не canonicalize: на Windows он даёт путь с префиксом \\?\, в котором не работают прямые косые черты
    let assets = std::path::absolute(&assets).unwrap_or(assets);
    let (layout, roads) = match (Layout::load(&assets), Road::load_all(&assets)) {
        (Ok(l), Ok(r)) => (l, r),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("Нет данных мира в {}: {e}\nРаспакуйте sputnik-bevy-assets.7z рядом с программой, должна получиться папка assets.\nНажмите Enter.", assets.display());
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(1);
        }
    };
    // то же место, что в игре: 40 м по тракту, правая полоса
    let start = roads[0].at(40.0, 1.78);
    let radius = option("--radius").and_then(|v| v.parse().ok()).unwrap_or(4000.0);
    let size = option("--size").and_then(|v| { let (w, h) = v.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) }).unwrap_or((1280u32, 720u32));
    // без ограничения частотой монитора видно настоящую скорость
    let present_mode = if std::env::args().any(|a| a == "--novsync") { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync };
    // правки карты ложатся раньше всех, кто её читает
    let laid = Map::load(&assets).and_then(|mut map| Ok((edit::lay(&assets, layout, &mut map)?, map)));
    let laid = laid.and_then(|((world, models, editor, relief), map)| {
        let baked = Baked { assets: assets.clone(), layout: world.layout, start, radius, about: world.about, bans: world.bans, relief, models };
        let (land, player) = drive::setup(&baked, map)?;
        Ok((baked, editor, land, player))
    });
    let (baked, editor, land, player) = match laid {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Карта в {} не открылась: {e}\nНажмите Enter.", assets.display());
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(1);
        }
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin { primary_window: Some(Window { title: format!("СПУТНИК 2004, загрузка. {HELP}"), resolution: size.into(), present_mode, ..default() }), ..default() })
            .set(AssetPlugin { file_path: assets.to_string_lossy().into_owned(), ..default() }),
    )
    .add_plugins((FrameTimeDiagnosticsPlugin::default(), look::LookPlugin, light::LightPlugin, post::PostPlugin, dome::DomePlugin))
    .add_plugins((props::PropsPlugin, cards::CardsPlugin, blades::BladesPlugin, fx::FxPlugin, far::FarPlugin, drive::DrivePlugin, car::CarPlugin, camera::CameraPlugin, ui::UiPlugin))
    .insert_resource(ClearColor(Color::BLACK))
    .add_plugins((fleet::FleetPlugin, fauna::FaunaPlugin, audio::AudioPlugin, link::LinkPlugin, canvas::CanvasPlugin, probe::ProbePlugin, edit::EditPlugin))
    .insert_resource(DirectionalLightShadowMap { size: 2048 })
    .insert_resource(baked)
    .insert_resource(editor)
    .insert_resource(land)
    .insert_resource(player)
    .init_resource::<Mode>()
    .add_systems(Startup, stage)
    .add_systems(Update, speed);
    // время каждого прохода видеокарты нужно только замеру
    if std::env::args().any(|a| a == "--probe" || a == "--novsync") {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    if let Some(path) = option("--shot") {
        app.insert_resource(Shot { path, frames: 0, taken: false }).add_systems(Update, shoot);
    }
    app.run();
}

/// Кадры в секунду и время кадра в заголовке окна.
fn speed(mut next: Local<f64>, time: Res<Time<Real>>, store: Res<DiagnosticsStore>, player: Res<drive::Player>, mut windows: Query<&mut Window>) {
    let now = time.elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + 0.25;
    if let Some(fps) = store.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()) {
        for mut w in &mut windows {
            let car = &player.car;
            let gear = if car.gear == 0 { "R".into() } else { car.gear.to_string() };
            w.title = format!("СПУТНИК 2004: {fps:.0} к/с, {:.1} мс | {:.0} км/ч, передача {gear}, {:.0} об/мин | {}", 1000.0 / fps.max(0.001), car.speed() * 3.6, car.rpm, if player.hint.is_empty() { HELP } else { &player.hint });
        }
    }
}

fn stage(mut commands: Commands) {
    commands.spawn((
        // глубину читает постобработка
        Camera3d { depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(), ..default() },
        Projection::Perspective(PerspectiveProjection { fov: 58f32.to_radians(), near: 0.3, far: 14000.0, ..default() }),
        Transform::default(),
        post::camera(),
        // отбор и отсечение считает видеокарта, закрытое холмами и домами не рисуется
        NoCpuCulling,
        DepthPrepass,
        OcclusionCulling,
    ));
}

#[derive(Resource)]
struct Shot {
    path: String,
    frames: u32,
    taken: bool,
}

/// Снимок после того, как соберутся шейдеры и уедут на видеокарту сетки.
fn shoot(mut shot: ResMut<Shot>, mut commands: Commands, pipelines: Res<post::Waiting>, device: Option<Res<bevy::render::renderer::RenderDevice>>, time: Res<Time<Real>>) {
    shot.frames += 1;
    let left = pipelines.left();
    if shot.frames % 10 == 1 {
        info!("кадр {}, {:.0} с, шейдеров в работе {left}", shot.frames, time.elapsed_secs());
    }
    // шейдер с ошибкой остаётся в очереди навсегда: через две минуты снимаем как есть
    if !shot.taken && shot.frames >= 8 && (left == 0 || time.elapsed_secs() > 120.0) {
        shot.taken = true;
        info!("снимок на кадре {}, {:.0} с", shot.frames, time.elapsed_secs());
        if let Some(mb) = device.as_deref().and_then(probe::memory) {
            info!("видеопамять {mb} МБ");
        }
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(shot.path.clone())).observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        });
    }
}
