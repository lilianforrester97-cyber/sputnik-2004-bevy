//! Постобработка на видеокарте: затенение касаний, сияние, лучи, итоговая кривая. Шейдер в assets/shaders/post.wesl.
use crate::{camera::Eye, look::Looks};
use bevy::{
    core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d},
    prelude::*,
    render::{
        diagnostic::RecordDiagnostics,
        ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, storage_buffer_read_only_sized, texture_2d, texture_depth_2d, texture_depth_2d_multisampled},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        storage::GpuShaderBuffer,
        texture::{CachedTexture, TextureCache},
        view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget},
    },
};

/// Свет хранится в 16 битах на канал, сияние в 11: вдвое меньше памяти.
const GLOW: TextureFormat = TextureFormat::Rg11b10Ufloat;
const SHADE: TextureFormat = TextureFormat::Rg16Float;

pub struct PostPlugin;
impl Plugin for PostPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<Finish>::default()).init_resource::<Waiting>();
        let waiting = app.world().resource::<Waiting>().clone();
        let Some(r) = app.get_sub_app_mut(RenderApp) else { return };
        r.insert_resource(waiting)
            .add_systems(ExtractSchedule, share)
            .add_systems(Render, count.in_set(RenderSystems::Cleanup))
            .add_systems(RenderStartup, pipelines)
            .add_systems(Render, textures.in_set(RenderSystems::PrepareResources))
            .add_systems(Core3d, draw.in_set(Core3dSystems::PostProcess));
    }
}

/// Камера с нашей обработкой.
#[derive(Component, Default, Clone, Copy, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Finish;

/// Сколько конвейеров ещё собирается: снимок ждёт, пока их не останется.
#[derive(Resource, Clone)]
pub struct Waiting(std::sync::Arc<std::sync::atomic::AtomicUsize>);
impl Default for Waiting {
    fn default() -> Self {
        Waiting(std::sync::Arc::new(usize::MAX.into()))
    }
}
impl Waiting {
    pub fn left(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}
fn count(w: Res<Waiting>, cache: Res<PipelineCache>) {
    w.0.store(cache.waiting_pipelines().count(), std::sync::atomic::Ordering::Relaxed);
}

/// Буфер света, который видит и постобработка.
#[derive(Resource)]
struct Shared(AssetId<bevy::render::storage::ShaderBuffer>);

/// Сила размытия дали; 0 значит режим выключен и проходов нет.
#[derive(Resource)]
struct Vista(f32);

fn share(mut commands: Commands, main: Res<MainWorld>, have: Option<Res<Shared>>) {
    if let Some(s) = main.get_resource::<crate::light::Detail>() {
        commands.insert_resource(Vista(s.blur));
    }
    if have.is_none()
        && let Some(l) = main.get_resource::<Looks>()
    {
        commands.insert_resource(Shared(l.world.id()));
    }
}

/// Проходы. У каждого своя пара: для глубины со сглаживанием и без.
#[derive(Resource)]
struct Passes {
    layout: [BindGroupLayoutDescriptor; 2],
    smp: Sampler,
    ao: [CachedRenderPipelineId; 2],
    ao_blur: [CachedRenderPipelineId; 2],
    bright: [CachedRenderPipelineId; 2],
    down: [CachedRenderPipelineId; 2],
    up: [CachedRenderPipelineId; 2],
    rays: [CachedRenderPipelineId; 2],
    end: [CachedRenderPipelineId; 2],
    far: [CachedRenderPipelineId; 2],
    soft: [[CachedRenderPipelineId; 2]; 3],
}

fn pipelines(mut commands: Commands, device: Res<RenderDevice>, server: Res<AssetServer>, full: Res<FullscreenShader>, cache: Res<PipelineCache>) {
    let picture = || texture_2d(TextureSampleType::Float { filterable: true });
    let layout = [false, true].map(|multi| {
        let depth = if multi { texture_depth_2d_multisampled() } else { texture_depth_2d() };
        BindGroupLayoutDescriptor::new(
            if multi { "post_layout_msaa" } else { "post_layout" },
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    storage_buffer_read_only_sized(false, std::num::NonZeroU64::new(crate::light::ROWS as u64 * 16)),
                    sampler(SamplerBindingType::Filtering),
                    picture(),
                    picture(),
                    depth,
                    picture(),
                    picture(),
                    picture(),
                    picture(),
                ),
            ),
        )
    });
    let shader: Handle<Shader> = server.load("shaders/post.wesl");
    let make = |entry: &'static str, format: TextureFormat| {
        [0, 1].map(|multi| {
            let mut shader_defs = vec![bevy::shader::ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 0)];
            if multi == 1 {
                shader_defs.push("MULTISAMPLED".into());
            }
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(format!("post_{entry}").into()),
                layout: vec![layout[multi].clone()],
                vertex: full.to_vertex_state(),
                fragment: Some(FragmentState { shader: shader.clone(), shader_defs, entry_point: Some(entry.into()), targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })], ..default() }),
                ..default()
            })
        })
    };
    let smp = device.create_sampler(&SamplerDescriptor { label: Some("post"), mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..default() });
    let passes = Passes {
        ao: make("ao", SHADE),
        ao_blur: make("ao_blur", SHADE),
        bright: make("bright", GLOW),
        down: make("down", GLOW),
        up: make("up", GLOW),
        rays: make("rays", GLOW),
        end: make("end", TextureFormat::Rgba16Float),
        far: make("far", TextureFormat::Rgba16Float),
        soft: ["soft1", "soft2", "soft3"].map(|n| make(n, TextureFormat::Rgba16Float)),
        layout,
        smp,
    };
    commands.insert_resource(passes);
}

/// Промежуточные картинки одной камеры.
#[derive(Component)]
struct Sheets {
    ao: [CachedTexture; 2],
    down: Vec<CachedTexture>,
    up: Vec<CachedTexture>,
    ray: CachedTexture,
    /// размытая даль: половинный кадр и три круга в четверть
    far: Option<[CachedTexture; 4]>,
}

fn textures(mut commands: Commands, vista: Option<Res<Vista>>, device: Res<RenderDevice>, mut cache: ResMut<TextureCache>, views: Query<(Entity, &ExtractedView), With<Finish>>) {
    for (e, view) in &views {
        let (w, h) = (view.viewport.z, view.viewport.w);
        if w == 0 || h == 0 {
            continue;
        }
        let mut make = |label: &'static str, k: u32, format: TextureFormat| {
            cache.get(
                &device,
                TextureDescriptor {
                    label: Some(label),
                    size: Extent3d { width: (w >> k).max(2), height: (h >> k).max(2), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        };
        let sheets = Sheets {
            ao: [make("post_ao", 1, SHADE), make("post_ao_blur", 1, SHADE)],
            down: (1..=5).map(|k| make("post_down", k, GLOW)).collect(),
            up: (1..=4).map(|k| make("post_up", k, GLOW)).collect(),
            ray: make("post_ray", 2, GLOW),
            far: vista.as_ref().filter(|v| v.0 > 0.01).map(|_| [("post_far", 1), ("post_soft1", 2), ("post_soft2", 2), ("post_soft3", 2)].map(|(n, k)| make(n, k, TextureFormat::Rgba16Float))),
        };
        commands.entity(e).insert(sheets);
    }
}

fn draw(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &Sheets, &Msaa), With<Finish>>,
    passes: Option<Res<Passes>>,
    shared: Option<Res<Shared>>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (Some(p), Some(shared)) = (passes, shared) else { return };
    let (target, depth, s, msaa) = view.into_inner();
    let Some(light) = buffers.get(shared.0) else { return };
    let k = usize::from(msaa.samples() > 1);
    let ready = |id: &[CachedRenderPipelineId; 2]| cache.get_render_pipeline(id[k]);
    let (Some(ao), Some(blur), Some(bright), Some(down), Some(up), Some(rays), Some(end), Some(far), Some(soft1), Some(soft2), Some(soft3)) = (ready(&p.ao), ready(&p.ao_blur), ready(&p.bright), ready(&p.down), ready(&p.up), ready(&p.rays), ready(&p.end), ready(&p.far), ready(&p.soft[0]), ready(&p.soft[1]), ready(&p.soft[2])) else {
        return;
    };
    let layout = cache.get_bind_group_layout(&p.layout[k]);
    let z = depth.texture().create_view(&TextureViewDescriptor { aspect: TextureAspect::DepthOnly, ..default() });
    let write = target.post_process_write();
    let scene = write.source;
    let watch = ctx.diagnostic_recorder();
    let watch = watch.as_deref();
    let span = watch.time_span(ctx.command_encoder(), "post");
    // незанятые места закрываются любой картинкой, в которую этот проход не пишет
    let mut pass = |label: &str, pipeline: &RenderPipeline, to: &TextureView, [src, add, shade, beams, soft_a, soft_b]: [&TextureView; 6]| {
        let group = device.create_bind_group(label, &layout, &BindGroupEntries::sequential((light.buffer.as_entire_binding(), &p.smp, src, add, &z, shade, beams, soft_a, soft_b)));
        let mut r = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: Operations::default() })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        r.set_pipeline(pipeline);
        r.set_bind_group(0, &group, &[]);
        r.draw(0..3, 0..1);
    };
    let v = |t: &CachedTexture| t.default_view.clone();
    let (a0, a1, ray) = (v(&s.ao[0]), v(&s.ao[1]), v(&s.ray));
    let d: Vec<TextureView> = s.down.iter().map(v).collect();
    let u: Vec<TextureView> = s.up.iter().map(v).collect();
    let only = |src| [src, scene, scene, scene, scene, scene];
    pass("post_ao", ao, &a0, only(scene));
    pass("post_ao_blur", blur, &a1, only(&a0));
    pass("post_bright", bright, &d[0], only(scene));
    for i in 1..5 {
        pass("post_down", down, &d[i], only(&d[i - 1]));
    }
    for i in (0..4).rev() {
        pass("post_up", up, &u[i], [if i == 3 { &d[4] } else { &u[i + 1] }, &d[i], scene, scene, scene, scene]);
    }
    pass("post_rays", rays, &ray, only(scene));
    let soft = s.far.as_ref().map(|f| f.each_ref().map(v));
    if let Some([f, s1, s2, s3]) = &soft {
        pass("post_far", far, f, only(scene));
        pass("post_soft1", soft1, s1, only(f));
        pass("post_soft2", soft2, s2, only(s1));
        pass("post_soft3", soft3, s3, only(s2));
    }
    let (soft_a, soft_b) = soft.as_ref().map_or((scene, scene), |f| (&f[1], &f[3]));
    pass("post_end", end, write.destination, [scene, &u[0], &a1, &ray, soft_a, soft_b]);
    span.end(ctx.command_encoder());
}

/// Что ставить на камеру, чтобы картинку доводила наша обработка, а не Bevy.
pub fn camera() -> impl Bundle {
    (Eye, Finish, bevy::camera::Hdr, bevy::core_pipeline::tonemapping::Tonemapping::None, bevy::core_pipeline::tonemapping::DebandDither::Disabled, Msaa::Sample4)
}
