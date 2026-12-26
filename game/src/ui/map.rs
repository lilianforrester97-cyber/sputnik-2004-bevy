//! Большая карта: рисуется один раз в фоновой задаче, поверх при открытии ложатся машины.
use super::{Fonts, Screen, Ui, Unit, kit::picture};
use crate::{
    Baked,
    drive::{Land, Player},
};
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use sputnik_draw::{
    Canvas, hex,
    world::{self, Place, Scale, Woods},
};
use std::sync::Arc;

/// Места с именами и густота леса: нужны обеим картам и подписям в езде.
#[derive(Resource)]
pub struct Sights {
    pub places: Arc<Vec<Place>>,
    woods: Arc<Woods>,
}

/// Чужие машины для карт. Пока их нет, списки пусты; заполняет тот, кто ведёт машины.
#[derive(Resource, Default)]
pub struct Marks {
    /// (x, z)
    pub parked: Vec<[f64; 2]>,
    pub trailers: Vec<[f64; 2]>,
    /// (место, направление)
    pub traffic: Vec<([f64; 2], [f64; 2])>,
    /// Ближайшая чужая, для карты вокруг машины.
    pub other: Option<[f64; 2]>,
}

pub fn sights(mut commands: Commands, world: Res<Baked>, land: Res<Land>) {
    let places = world::places_of(&world.about, &land.map);
    let mut woods = Woods::default();
    for k in world.layout.kinds.iter().filter(|k| k.cls == "tree") {
        world.layout.places(k).for_each(|p| woods.add(p.pos[0] as f64, p.pos[2] as f64));
    }
    commands.insert_resource(Sights { places: places.into(), woods: woods.into() });
}

#[derive(Component)]
pub struct BigPicture;

#[derive(Resource, Default)]
pub struct Big {
    base: Option<Canvas>,
    work: Option<Task<Canvas>>,
    shown: bool,
}

impl Big {
    /// Карту поправили: при следующем открытии она нарисуется заново.
    pub fn forget(&mut self) {
        (self.base, self.work) = (None, None);
    }
    /// Место под щелчком: `at` доли окна.
    pub fn pick(&self, s: &Sights, at: Vec2) -> Option<[f64; 2]> {
        let c = self.base.as_ref()?;
        let scale = Scale::new(c.w, c.h);
        scale.pick(&s.places, at.x as f64 * c.w as f64, at.y as f64 * c.h as f64).map(|p| [p.x, p.z])
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show(ui: Res<Ui>, unit: Res<Unit>, fonts: Res<Fonts>, sights: Res<Sights>, land: Res<Land>, marks: Res<Marks>, player: Res<Player>, mut big: ResMut<Big>, mut images: ResMut<Assets<Image>>, mut node: Single<&mut ImageNode, With<BigPicture>>) {
    let open = ui.screen == Screen::Map;
    let size = unit.size;
    // первая карта готовится заранее, новая при другом размере окна только когда её открыли
    let fits = big.base.as_ref().is_some_and(|c| (c.w, c.h) == (size.x, size.y));
    if !fits && big.work.is_none() && (big.base.is_none() || open) && (!ui.still || open) {
        let (map, places, woods, face) = (land.map.clone(), sights.places.clone(), sights.woods.clone(), fonts.face.clone());
        let draw = move || world::draw(size.x, size.y, &map, &places, &woods, &face);
        if ui.still {
            (big.base, big.shown) = (Some(draw()), false);
        } else {
            big.work = Some(AsyncComputeTaskPool::get().spawn(async move { draw() }));
        }
    }
    if let Some(c) = big.work.as_mut().and_then(|t| block_on(poll_once(t))) {
        (big.base, big.work, big.shown) = (Some(c), None, false);
    }
    if !open {
        if big.shown {
            big.shown = false;
        }
        return;
    }
    if big.shown {
        return;
    }
    let Some(base) = &big.base else { return };
    let (mut c, s) = (base.clone(), Scale::new(base.w, base.h));
    for p in &marks.parked {
        world::dot(&mut c, &s, *p, hex(0xf6efe6));
    }
    for p in &marks.trailers {
        world::dot(&mut c, &s, *p, hex(0xffb04a));
    }
    for (p, d) in &marks.traffic {
        world::arrow(&mut c, &s, *p, *d, hex(0xd8372c));
    }
    let car = &player.car;
    world::arrow(&mut c, &s, [car.p.x, car.p.z], [car.f.x, car.f.z], hex(0x2f7bff));
    node.image = images.add(picture(&c));
    big.shown = true;
}
