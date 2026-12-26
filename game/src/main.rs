//! Просмотрщик запечённого мира «Спутник 2004» и точка входа будущей игры.
//! Показывает карту, предметы и BMW на тракте, летать мышью и WASD. Своих шейдеров, неба и физики здесь ещё нет.
//!
//! cargo run -p sputnik -- [--radius 900] [--assets папка] [--size 1280x720] [--novsync] [--shot кадр.png]
//! radius: сколько метров вокруг старта заселять предметами; shot: снять кадр и выйти.
mod car;
mod props;

use bevy::{
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    gltf::GltfPlugin,
    light::CascadeShadowConfigBuilder,
    mesh::{MeshVertexAttribute, VertexFormat},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    window::PresentMode,
};
use sputnik_core::{
    data::Layout,
    road::{OnRoad, Road},
};
use std::path::PathBuf;

/// `_AX` в GLB: вид поверхности, качание на ветру, затенение, код коры и окон. Понадобится общему шейдеру.
pub const ATTRIBUTE_AX: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAx", 770_204_001, VertexFormat::Unorm8x4);
/// `_AN` у рельефа: гладкая нормаль и доля сглаживания света.
pub const ATTRIBUTE_AN: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAn", 770_204_002, VertexFormat::Snorm8x4);
/// `_AR` и `_AS` у дорог: место поперёк и вдоль, износ, край, устья.
pub const ATTRIBUTE_AR: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAr", 770_204_003, VertexFormat::Float32x4);
pub const ATTRIBUTE_AS: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAs", 770_204_004, VertexFormat::Float32x4);
/// `_AE` у реки и озера: доля пути от середины к берегу.
pub const ATTRIBUTE_AE: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAe", 770_204_005, VertexFormat::Float32);
/// `_AF` у водопадов: поперёк, вдоль, доля пути вниз, крутизна.
pub const ATTRIBUTE_AF: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAf", 770_204_006, VertexFormat::Float32x4);

const HELP: &str = "Правая кнопка мыши: смотреть, WASD, Q, E: летать, Shift: быстрее";

#[derive(Resource)]
pub struct Baked {
    pub assets: PathBuf,
    pub layout: Layout,
    pub start: OnRoad,
    pub radius: f32,
}

/// Значение ключа командной строки: `--radius 900`.
fn option(name: &str) -> Option<String> {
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
    let radius = option("--radius").and_then(|v| v.parse().ok()).unwrap_or(900.0);
    let size = option("--size").and_then(|v| { let (w, h) = v.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) }).unwrap_or((1280u32, 720u32));
    // без ограничения частотой монитора видно настоящую скорость
    let present_mode = if std::env::args().any(|a| a == "--novsync") { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin { primary_window: Some(Window { title: format!("СПУТНИК 2004, загрузка. {HELP}"), resolution: size.into(), present_mode, ..default() }), ..default() })
            .set(AssetPlugin { file_path: assets.to_string_lossy().into_owned(), ..default() })
            .set(
                // в файле они с подчёркиванием, но загрузчик его отбрасывает, хотя в документации 0.20.1 сказано иначе
                GltfPlugin::default()
                    .add_custom_vertex_attribute("AX", ATTRIBUTE_AX)
                    .add_custom_vertex_attribute("AN", ATTRIBUTE_AN)
                    .add_custom_vertex_attribute("AR", ATTRIBUTE_AR)
                    .add_custom_vertex_attribute("AS", ATTRIBUTE_AS)
                    .add_custom_vertex_attribute("AE", ATTRIBUTE_AE)
                    .add_custom_vertex_attribute("AF", ATTRIBUTE_AF),
            ),
    )
    .add_plugins((FrameTimeDiagnosticsPlugin::default(), FreeCameraPlugin, props::PropsPlugin, car::CarPlugin))
    .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
    .insert_resource(GlobalAmbientLight { color: Color::srgb(0.80, 0.86, 1.0), brightness: 900.0, ..default() })
    .insert_resource(Baked { assets, layout, start, radius })
    .add_systems(Startup, stage)
    .add_systems(Update, speed);
    if let Some(path) = option("--shot") {
        app.insert_resource(Shot { path, frames: 0, ready: None, taken: false }).add_systems(Update, shoot);
    }
    app.run();
}

/// Кадры в секунду и время кадра в заголовке окна.
fn speed(mut next: Local<f64>, time: Res<Time<Real>>, store: Res<DiagnosticsStore>, mut windows: Query<&mut Window>) {
    let now = time.elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + 0.5;
    if let Some(fps) = store.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()) {
        for mut w in &mut windows {
            w.title = format!("СПУТНИК 2004: {fps:.0} к/с, {:.1} мс. {HELP}", 1000.0 / fps.max(0.001));
        }
    }
}

fn stage(mut commands: Commands, world: Res<Baked>) {
    let p = Vec3::from_array(world.start.pos.map(|v| v as f32));
    let dir = Vec3::new(world.start.dir[0] as f32, 0.0, world.start.dir[1] as f32);
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: 58f32.to_radians(), near: 0.3, far: 14000.0, ..default() }),
        Transform::from_translation(p - dir * 7.5 + Vec3::Y * 2.6 + dir.cross(Vec3::Y) * 2.0).looking_at(p + dir * 5.0 + Vec3::Y, Vec3::Y),
        FreeCamera { walk_speed: 14.0, run_speed: 90.0, ..default() },
    ));
    commands.spawn((
        DirectionalLight { color: Color::srgb(1.0, 0.93, 0.80), illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(-0.55, 0.62, 0.40).looking_at(Vec3::ZERO, Vec3::Y),
        // две карты теней, как в игре: до 62 м и до 230 м
        CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: 62.0, maximum_distance: 230.0, ..default() }.build(),
    ));
}

#[derive(Resource)]
struct Shot {
    path: String,
    frames: u32,
    /// Когда загрузилось всё, что просили.
    ready: Option<f64>,
    taken: bool,
}

fn shoot(mut shot: ResMut<Shot>, mut commands: Commands, server: Res<AssetServer>, wanted: Res<props::Wanted>, time: Res<Time<Real>>) {
    let now = time.elapsed_secs_f64();
    let Some(ready) = shot.ready else {
        let failed = wanted.0.iter().filter(|h| server.load_state(*h).is_failed()).count();
        if wanted.0.iter().filter(|h| server.is_loaded_with_dependencies(*h)).count() + failed == wanted.0.len() {
            info!("мир загружен за {now:.0} с: сеток и сцен {}, не открылось {failed}", wanted.0.len());
            shot.ready = Some(now);
        }
        return;
    };
    shot.frames += 1;
    // первые кадры уходят на сборку шейдеров
    if !shot.taken && (shot.frames >= 20 || (shot.frames >= 4 && now - ready > 15.0)) {
        shot.taken = true;
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(shot.path.clone())).observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        });
    }
}
