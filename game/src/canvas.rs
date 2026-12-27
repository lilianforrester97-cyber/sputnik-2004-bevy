//! Разрешение и сглаживание по настройке «Графика». Если точек нужно не столько, сколько в окне, мир рисуется в свою картинку, а она растягивается на всё окно; приборы и меню всегда рисуются точка в точку.
use crate::{camera::Eye, ui::Settings};
use bevy::{
    camera::{ImageRenderTarget, RenderTarget},
    prelude::*,
    render::{render_resource::TextureFormat, renderer::RenderAdapter},
    window::WindowRef,
};
use sputnik_core::save::Quality;

pub struct CanvasPlugin;
impl Plugin for CanvasPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Canvas>().add_systems(Update, stretch);
    }
}

/// Точек на точку окна по каждой оси и выборок на точку: числа игры.
fn numbers(q: Quality) -> (f32, u32) {
    match q {
        Quality::Lite => (0.75, 1),
        Quality::Low => (0.8, 1),
        Quality::Medium => (1.0, 2),
        Quality::High => (1.0, 4),
        Quality::Ultra => (1.5, 4),
    }
}

#[derive(Resource, Default)]
struct Canvas {
    /// Размер картинки и масштаб окна; пусто, если мир рисуется прямо в окно.
    now: Option<(UVec2, f32)>,
    /// Камера окна и картинка на всё окно.
    own: Vec<Entity>,
    samples: u32,
}

fn stretch(
    mut commands: Commands,
    settings: Res<Settings>,
    adapter: Option<Res<RenderAdapter>>,
    window: Option<Single<&Window>>,
    eye: Single<(&mut RenderTarget, &mut Msaa), With<Eye>>,
    mut images: ResMut<Assets<Image>>,
    mut canvas: ResMut<Canvas>,
) {
    let Some(w) = window.filter(|w| w.physical_width() > 0 && w.physical_height() > 0) else { return };
    let (mut target, mut msaa) = eye.into_inner();
    let (px, samples) = numbers(settings.quality);
    // на плотных экранах точек и так вдвое больше: меньше одной на точку не бывает
    let px = if w.scale_factor() >= 1.5 { px.max(1.0) } else { px };

    if canvas.samples != samples {
        canvas.samples = samples;
        // две выборки умеют не все видеокарты
        let two = || adapter.as_ref().is_some_and(|a| [TextureFormat::Rgba16Float, TextureFormat::Depth32Float].iter().all(|f| a.get_texture_format_features(*f).flags.sample_count_supported(2)));
        *msaa = match samples {
            1 => Msaa::Off,
            2 if two() => Msaa::Sample2,
            _ => Msaa::Sample4,
        };
    }

    let want = (px != 1.0).then(|| ((w.physical_size().as_vec2() * px).round().as_uvec2().max(UVec2::splat(16)), w.scale_factor() * px));
    if canvas.now == want {
        return;
    }
    canvas.now = want;
    for e in canvas.own.drain(..) {
        commands.entity(e).despawn();
    }
    let Some((size, scale_factor)) = want else {
        *target = RenderTarget::Window(WindowRef::Primary);
        return;
    };
    let handle = images.add(Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None));
    let all = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    canvas.own = vec![
        commands.spawn((Camera2d, Camera { order: 1, clear_color: Color::BLACK.into(), ..default() }, Msaa::Off, IsDefaultUiCamera)).id(),
        commands.spawn((all, ImageNode::new(handle.clone()), GlobalZIndex(i32::MIN))).id(),
    ];
    *target = RenderTarget::Image(ImageRenderTarget { handle, scale_factor });
}
