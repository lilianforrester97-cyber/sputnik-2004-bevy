//! Сохранение: читается при запуске, пишется при паузе, смене машины и цвета, каждой настройке и выходе.
use super::{Garage, Settings};
use crate::{
    camera::Rig,
    drive::{Land, Player},
    fleet::Convoy,
    light::Skies,
    option,
};
use bevy::prelude::*;
use sputnik_core::{
    fleet::Ride,
    save::{self, Quality, Save},
    sky::{Look, Weather},
};
use std::path::PathBuf;

#[derive(Resource)]
pub struct Keep {
    /// `None`: проверочный запуск, сохранение не трогается.
    file: Option<PathBuf>,
    save: Save,
    /// Через сколько секунд записать.
    wait: Option<f32>,
}
impl Keep {
    /// Записать скоро: ползунок не должен писать файл на каждом шаге.
    pub fn soon(&mut self) {
        self.wait.get_or_insert(0.5);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn restore(mut commands: Commands, land: Res<Land>, mut settings: ResMut<Settings>, mut garage: ResMut<Garage>, mut pl: ResMut<Player>, mut skies: ResMut<Skies>) {
    // снимки и проверочные заезды не зависят от того, что наиграно, и сами ничего не пишут
    let probe = ["--shot", "--drive", "--place"].iter().any(|k| option(k).is_some());
    let file = if probe { None } else { save::file() };
    // снимкам качество задаёт ключ
    if let Some(q) = option("--quality").and_then(|v| Quality::ALL.iter().find(|q| format!("{q:?}").eq_ignore_ascii_case(&v))) {
        settings.quality = *q;
    }
    let Some(path) = &file else {
        commands.insert_resource(Keep { file, save: Save::default(), wait: None });
        return;
    };
    let s = Save::load(path);
    settings.0 = s.settings.clone();
    let (id, color, paint, kit) = &s.ride;
    if let Some(pass) = land.cars.get(id).filter(|p| !p.trailer) {
        pl.car.setup(pass.clone());
        pl.id = id.clone();
        pl.ride = Ride { id: id.clone(), paint: *paint, opt: kit.as_ref().and_then(|k| k.as_u64()).map(|k| k as usize), dirt: s.dirt.unwrap_or_default() };
        garage.color = color.clone();
    }
    let (road, m, dir) = &s.at;
    pl.car.place(&land.map, 0, 40.0, 1.78, 1.0);
    if let Some(r) = land.map.road_id(road) {
        let road = &land.map.roads[r];
        let m = if road.closed { m.rem_euclid(road.len) } else { m.clamp(8.0, (road.len - 8.0).max(8.0)) };
        pl.car.place(&land.map, r, m, road.kind.lane * dir, *dir);
    }
    pl.car.km = s.km;
    pl.snap();
    // ключи запуска главнее
    let env = &mut skies.sky.env;
    if option("--time").is_none() {
        env.time = s.time;
    }
    if option("--weather").is_none() {
        env.weather = Weather::by_id(&s.weather).unwrap_or_default();
        env.auto = s.weather_auto;
    }
    skies.sky.fast = true;
    skies.sky.update(0.0, Look::default());
    skies.sky.fast = false;
    commands.insert_resource(Keep { file, save: s, wait: None });
}

/// Прицеп, с которым вышли из игры, снова за машиной.
pub fn hang(keep: Res<Keep>, land: Res<Land>, mut convoy: ResMut<Convoy>, mut pl: ResMut<Player>) {
    if keep.save.tow >= 0 && convoy.give(&mut pl, &land.map, keep.save.tow) {
        pl.snap();
    }
}

/// Настройки действуют сразу. Качество, деревья, трава, даль, размытие и громкости читают из `Settings` их хозяева.
pub fn apply(settings: Res<Settings>, mut keep: ResMut<Keep>, mut pl: ResMut<Player>, mut skies: ResMut<Skies>, mut rig: ResMut<Rig>, mut first: Local<bool>) {
    if !settings.is_changed() {
        return;
    }
    skies.day = settings.day_minutes;
    skies.adv = settings.adv;
    rig.sens = settings.sens;
    pl.car.auto = settings.auto;
    if settings.auto && pl.car.gear == 0 && pl.car.speed() < 1.0 {
        pl.car.gear = 1;
    }
    // первый раз это только что прочитанное
    if std::mem::replace(&mut *first, true) {
        keep.soon();
    }
}

fn gather(keep: &mut Keep, settings: &Settings, garage: &Garage, land: &Land, pl: &Player, skies: &Skies, convoy: &Convoy) {
    let (car, env, s) = (&pl.car, &skies.sky.env, &mut keep.save);
    s.settings = settings.0.clone();
    (s.time, s.weather, s.weather_auto, s.km) = (env.time, env.weather.id().into(), env.auto, car.km);
    s.ride = (pl.id.clone(), garage.color.clone(), pl.ride.paint, pl.ride.opt.map(|k| (k as u64).into()));
    s.dirt = Some(pl.ride.dirt);
    s.tow = convoy.towed();
    let (r, m) = land.map.nearest(car.p.x, car.p.z);
    let a = land.map.at(r, m, 0.0);
    s.at = (land.map.roads[r].id.clone(), m.round(), if car.f.x * a.tx + car.f.z * a.tz >= 0.0 { 1.0 } else { -1.0 });
}

fn write(keep: &mut Keep) {
    keep.wait = None;
    if let Some(f) = &keep.file
        && let Err(e) = keep.save.store(f)
    {
        warn!("сохранение не записано в {}: {e}", f.display());
    }
}

#[allow(clippy::too_many_arguments)]
pub fn store(time: Res<Time<Real>>, mut keep: ResMut<Keep>, settings: Res<Settings>, garage: Res<Garage>, land: Res<Land>, pl: Res<Player>, skies: Res<Skies>, convoy: Res<Convoy>) {
    let Some(wait) = keep.wait else { return };
    if wait > 0.0 {
        keep.wait = Some(wait - time.delta_secs());
        return;
    }
    gather(&mut keep, &settings, &garage, &land, &pl, &skies, &convoy);
    write(&mut keep);
}

/// Закрыли окно.
#[allow(clippy::too_many_arguments)]
pub fn leave(mut exit: MessageReader<AppExit>, mut keep: ResMut<Keep>, settings: Res<Settings>, garage: Res<Garage>, land: Res<Land>, pl: Res<Player>, skies: Res<Skies>, convoy: Res<Convoy>) {
    if exit.read().next().is_some() && keep.file.is_some() {
        gather(&mut keep, &settings, &garage, &land, &pl, &skies, &convoy);
        write(&mut keep);
    }
}
