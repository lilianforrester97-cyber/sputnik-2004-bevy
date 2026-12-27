//! Настройки из меню доходят до картинки и звука, чужие машины до карт.
use crate::{audio::Sound, drive::Player, fleet::Convoy, light::Detail, option, ui};
use bevy::{light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap}, prelude::*};
use sputnik_core::save::{Grass, Quality};
use sputnik_mixer::Volume;

pub struct LinkPlugin;
impl Plugin for LinkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, picture).add_systems(Update, (picture.run_if(resource_changed::<ui::Settings>), volume.run_if(resource_changed::<ui::Settings>), marks));
    }
}

/// Радиус травы, размер карты теней и докуда тени: числа игры.
fn numbers(q: Quality) -> (f32, usize, f32) {
    match q {
        Quality::Lite => (0.0, 1024, 60.0),
        Quality::Low => (55.0, 1024, 120.0),
        Quality::Medium => (80.0, 2048, 170.0),
        Quality::High => (120.0, 2048, 230.0),
        Quality::Ultra => (160.0, 4096, 280.0),
    }
}

/// Две карты теней, как в игре: ближняя до 27 % дальности, последние 10 % ближней переходят в дальнюю.
pub fn cascades(far: f32) -> CascadeShadowConfig {
    CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: far * 61.73 / 230.0, maximum_distance: far, overlap_proportion: 0.0995, minimum_distance: 0.3 }.build()
}

fn picture(s: Res<ui::Settings>, mut detail: ResMut<Detail>, mut map: ResMut<DirectionalLightShadowMap>, mut suns: Query<&mut CascadeShadowConfig>, mut was: Local<Option<Quality>>) {
    let (grass, size, far) = numbers(s.quality);
    let mut d = Detail { grass: if s.vista { grass.max(200.0) } else { grass }, thick: s.grass == Grass::Dense, blades: s.grass == Grass::Full, blur: if s.vista { s.blur as f32 } else { 0.0 } };
    // ключи запуска главнее
    let key = |k: &str| option(k).and_then(|v| v.parse::<f32>().ok());
    d.grass = key("--grass").unwrap_or(d.grass);
    d.blur = key("--blur").unwrap_or(d.blur);
    d.thick |= std::env::args().any(|a| a == "--thick");
    d.blades |= std::env::args().any(|a| a == "--blades");
    detail.set_if_neq(d);
    if was.replace(s.quality) != Some(s.quality) {
        map.size = size;
        suns.iter_mut().for_each(|mut c| *c = cascades(far));
    }
}

fn volume(s: Res<ui::Settings>, mut sound: ResMut<Sound>) {
    sound.volume = Volume { master: s.vol_master, engine: s.vol_engine, nature: s.vol_nature, radio: s.vol_radio };
}

fn marks(c: Res<Convoy>, pl: Res<Player>, mut m: ResMut<ui::Marks>) {
    let f = &c.fleet;
    m.parked.clear();
    m.parked.extend(f.parked.iter().map(|o| [o.at.p.x, o.at.p.z]));
    m.trailers.clear();
    m.trailers.extend(f.trailers.iter().filter_map(|t| t.body.as_ref()).map(|b| [b.p.x, b.p.z]));
    m.traffic.clear();
    m.traffic.extend(f.traffic.iter().filter(|t| t.live).map(|t| ([t.p.x, t.p.z], [t.f.x, t.f.z])));
    let far = |p: [f64; 2]| (p[0] - pl.car.p.x).hypot(p[1] - pl.car.p.z);
    m.other = m.traffic.iter().map(|t| t.0).min_by(|a, b| far(*a).total_cmp(&far(*b)));
}
