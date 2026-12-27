//! Материалы игры: шейдеры лежат в assets/shaders, общий свет и воздух приходят одним буфером.
use crate::{Baked, glb};
use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor, ImageType},
    mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef},
    pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin},
    prelude::*,
    reflect::TypePath,
    render::{
        render_resource::{AsBindGroup, CompareFunction, Extent3d, Face, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
        storage::ShaderBuffer,
    },
    shader::ShaderRef,
};
use std::path::Path;

pub struct LookPlugin;
impl Plugin for LookPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<PropLook>::default(),
            MaterialPlugin::<GroundLook>::default(),
            MaterialPlugin::<RoadLook>::default(),
            MaterialPlugin::<WaterLook>::default(),
            MaterialPlugin::<DecalLook>::default(),
            MaterialPlugin::<SignLook>::default(),
            MaterialPlugin::<CarLook>::default(),
            MaterialPlugin::<DomeLook>::default(),
            MaterialPlugin::<FarLook>::default(),
            MaterialPlugin::<CardLook>::default(),
            MaterialPlugin::<FxLook>::default(),
            MaterialPlugin::<WireLook>::default(),
            MaterialPlugin::<MarkLook>::default(),
        ))
        .add_systems(PreStartup, prepare);
    }
}

/// Общий буфер света, картинки и материалы, которые одни на весь мир.
#[derive(Resource, Clone)]
pub struct Looks {
    pub world: Handle<ShaderBuffer>,
    pub props: [Handle<PropLook>; 5],
}

fn prepare(mut commands: Commands, baked: Res<Baked>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut images: ResMut<Assets<Image>>, mut props: ResMut<Assets<PropLook>>) {
    let world = buffers.add(ShaderBuffer::from(vec![[0.0f32; 4]; crate::light::ROWS]));
    let tiles = images.add(tree_tiles(&baked.assets));
    let props = [Form::Solid, Form::Near, Form::Far, Form::FarSolid, Form::Grass].map(|form| props.add(PropLook { world: world.clone(), tiles: tiles.clone(), form }));
    commands.insert_resource(Looks { world, props });
}

type Spec = Result<(), SpecializedMeshPipelineError>;

/// Раскладка вершин по порядку и ключи шейдера. Зовётся и для кадра, и для глубины с тенями.
fn shape(d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, attributes: &[MeshVertexAttribute], defs: &[&'static str], cull: Option<Face>) -> Spec {
    // у прохода глубины вершинный шейдер читает только место, лишние места раскладки ему не мешают
    let list: Vec<_> = attributes.iter().enumerate().map(|(i, a)| a.at_shader_location(i as u32)).collect();
    d.vertex.buffers = vec![layout.0.get_layout(&list)?];
    d.primitive.cull_mode = cull;
    for def in defs {
        d.vertex.shader_defs.push((*def).into());
        if let Some(f) = &mut d.fragment {
            f.shader_defs.push((*def).into());
        }
    }
    Ok(())
}

/// Ступень дерева. Остальные предметы всегда Solid.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Form {
    Solid,
    /// ближняя форма, тает на 144..155 м
    Near,
    /// лёгкая форма: проступает и тает в портрет
    Far,
    /// лёгкая форма между этими полосами
    FarSolid,
    /// травинки: гнутся, к краю радиуса сжимаются
    Grass,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Form)]
pub struct PropLook {
    #[storage(0, read_only)]
    world: Handle<ShaderBuffer>,
    #[texture(1, dimension = "2d_array")]
    #[sampler(2)]
    tiles: Handle<Image>,
    form: Form,
}
impl From<&PropLook> for Form {
    fn from(m: &PropLook) -> Form {
        m.form
    }
}
impl Material for PropLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/prop.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/prop.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/prop_depth.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/prop_depth.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        // без Mask шейдер глубины не позовёт discard, и в тенях не будет дырок
        if matches!(self.form, Form::Near | Form::Far) { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque }
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        let defs: &[&str] = match key.bind_group_data {
            Form::Solid => &[],
            Form::Near => &["MELT_NEAR"],
            Form::Far => &["MELT_FAR", "FAR_FORM"],
            Form::FarSolid => &["FAR_FORM"],
            Form::Grass => &["GRASS"],
        };
        shape(d, layout, &[glb::POS16, glb::COLOR8, glb::AX, glb::AU], defs, None)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct GroundLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    pub gravel: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub dirt: Handle<Image>,
}
impl Material for GroundLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/ground.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/ground.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/flat_depth.wesl".into()
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, glb::COLOR8, glb::AX, glb::AN], &[], Some(Face::Back))
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Paved)]
pub struct RoadLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    pub gravel: Handle<Image>,
    #[texture(3)]
    pub gravel_n: Handle<Image>,
    #[texture(4)]
    pub top: Handle<Image>,
    #[texture(5)]
    pub top_n: Handle<Image>,
    #[texture(6)]
    pub old: Handle<Image>,
    #[texture(7)]
    pub old_n: Handle<Image>,
    pub paved: bool,
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Paved(bool);
impl From<&RoadLook> for Paved {
    fn from(m: &RoadLook) -> Paved {
        Paved(m.paved)
    }
}
impl Material for RoadLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/road.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/road.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/flat_depth.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.paved { AlphaMode::Opaque } else { AlphaMode::Blend }
    }
    fn depth_bias(&self) -> f32 {
        // край грунтовки прозрачный: она рисуется раньше всего прозрачного
        if self.paved { 0.0 } else { -10.0 * ORDER }
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        if key.bind_group_data.0 {
            return shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, glb::AR, glb::AS], &["ASPHALT"], Some(Face::Back));
        }
        lift(d, 1, 1.0);
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, glb::AR], &[], Some(Face::Back))
    }
}

/// Приподнять поверхность к глазу: глубина обратная, поэтому плюс.
fn lift(d: &mut RenderPipelineDescriptor, constant: i32, slope: f32) {
    if let Some(z) = &mut d.depth_stencil {
        z.bias.constant += constant;
        z.bias.slope_scale += slope;
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Water {
    River,
    Lake,
    Falls,
    Brook,
}
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Water)]
pub struct WaterLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    pub kind: Water,
}
impl From<&WaterLook> for Water {
    fn from(m: &WaterLook) -> Water {
        m.kind
    }
}
impl Material for WaterLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
    fn enable_prepass() -> bool {
        false // река качается, отдельная глубина для неё не нужна
    }
    fn enable_shadows() -> bool {
        false
    }
    fn alpha_mode(&self) -> AlphaMode {
        if matches!(self.kind, Water::Falls | Water::Brook) { AlphaMode::Blend } else { AlphaMode::Opaque }
    }
    fn depth_bias(&self) -> f32 {
        4.0 * ORDER
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        let (a, defs): (_, &[&str]) = match key.bind_group_data {
            Water::River => (glb::AE, &["RIVER"]),
            Water::Lake => (glb::AE, &["LAKE"]),
            Water::Falls => (glb::AF, &["FALLS"]),
            Water::Brook => (glb::AF, &["FALLS", "BROOK"]),
        };
        if key.bind_group_data == Water::Brook {
            lift(d, 8, 2.0);
        }
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, a], defs, None)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct DecalLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    pub picture: Handle<Image>,
    #[texture(3)]
    pub relief: Handle<Image>,
    /// x: глубина ямы, делённая на ширину
    #[uniform(4)]
    pub depth: Vec4,
}
impl Material for DecalLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/decal.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/decal.wesl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn depth_bias(&self) -> f32 {
        ORDER
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        lift(d, 4, 2.0);
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_UV_0, glb::ATX, glb::ATY], &[], None)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SignLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    pub picture: Handle<Image>,
    /// оттенок; w: свечение ночью
    #[uniform(3)]
    pub tint: Vec4,
}
impl Material for SignLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/sign.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/sign.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/flat_depth.wesl".into()
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_UV_0], &[], None)
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Glass(bool);
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Glass)]
pub struct CarLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    /// Краска, лампы и грязь всех машин, номер машины в `MeshTag`.
    #[storage(1, read_only)]
    pub cars: Handle<ShaderBuffer>,
    pub glass: bool,
}
impl From<&CarLook> for Glass {
    fn from(m: &CarLook) -> Glass {
        Glass(m.glass)
    }
}
impl Material for CarLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/car.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/car.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/flat_depth.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.glass { AlphaMode::Premultiplied } else { AlphaMode::Opaque }
    }
    fn depth_bias(&self) -> f32 {
        4.0 * ORDER
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        let defs: &[&str] = if key.bind_group_data.0 { &["GLASS"] } else { &[] };
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, crate::car::NORMAL, crate::car::PAINT], defs, Some(Face::Back))
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct DomeLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
}
impl Material for DomeLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/dome.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/dome.wesl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        if let Some(z) = &mut d.depth_stencil {
            z.depth_write_enabled = Some(false);
        }
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], &[], None)
    }
}

/// Облака-модели и дальние гряды.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Ranges)]
pub struct FarLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    /// Оттенок камня и вид гряды.
    #[uniform(1)]
    pub kind: Vec4,
    pub ranges: bool,
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ranges(bool);
impl From<&FarLook> for Ranges {
    fn from(m: &FarLook) -> Ranges {
        Ranges(m.ranges)
    }
}
impl Material for FarLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/far.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/far.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/flat_depth.wesl".into()
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        if key.bind_group_data.0 {
            shape(d, layout, &[Mesh::ATTRIBUTE_POSITION, glb::COLOR8, Mesh::ATTRIBUTE_NORMAL], &["RANGES"], Some(Face::Back))
        } else {
            shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], &["CLOUDS"], Some(Face::Back))
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sheet {
    Portrait,
    /// трава крестом
    Grass,
    /// трава дальше 150 м: одна карточка к камере
    Flat,
}
/// Карточки: дальний лес и трава.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Sheet)]
pub struct CardLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[storage(1, read_only)]
    pub cards: Handle<ShaderBuffer>,
    #[texture(2)]
    #[sampler(3)]
    pub picture: Handle<Image>,
    #[texture(4)]
    pub turns: Handle<Image>,
    #[uniform(5)]
    pub sizes: [Vec4; 4],
    pub sheet: Sheet,
}
impl From<&CardLook> for Sheet {
    fn from(m: &CardLook) -> Sheet {
        m.sheet
    }
}
impl Material for CardLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/card.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/card.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::AlphaToCoverage
    }
    // в проходе глубины от карточки остался бы целый прямоугольник
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        let defs: &[&str] = match key.bind_group_data {
            Sheet::Portrait => &["PORTRAIT"],
            Sheet::Grass => &["GRASS"],
            Sheet::Flat => &["GRASS", "FLAT"],
        };
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], defs, None)
    }
}

/// Слой частиц.
#[repr(C)]
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Layer {
    Rain,
    Splash,
    Snow,
    Drift,
    Leaves,
    Wisps,
    Wings,
    Moths,
    Soft,
    Hard,
    Tracks,
    Smoke,
    Halo,
    Glow,
    Blob,
    Lights,
    Fire,
    Cranes,
}
impl Layer {
    /// Ключ шейдера и место среди прозрачного: больше значит позже.
    fn about(self) -> (&'static str, f32) {
        match self {
            Layer::Rain => ("RAIN", 8.0),
            Layer::Splash => ("SPLASH", 3.0),
            Layer::Snow => ("SNOW", 8.0),
            Layer::Drift => ("DRIFT", 2.0),
            Layer::Leaves => ("LEAVES", 0.0),
            Layer::Wisps => ("WISPS", 4.0),
            Layer::Wings => ("WINGS", 0.0),
            Layer::Moths => ("MOTHS", 9.0),
            Layer::Soft => ("SOFT", 5.0),
            Layer::Hard => ("HARD", 6.0),
            Layer::Tracks => ("TRACKS", 1.0),
            Layer::Smoke => ("SMOKE", 3.0),
            Layer::Halo => ("HALO", 6.0),
            Layer::Glow => ("GLOW", 6.0),
            Layer::Blob => ("BLOB", 2.0),
            Layer::Lights => ("LIGHTS", 6.0),
            Layer::Fire => ("FIRE", 5.0),
            Layer::Cranes => ("CRANES", 0.0),
        }
    }
}
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Layer)]
pub struct FxLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
    #[storage(1, read_only)]
    pub fx: Handle<ShaderBuffer>,
    /// частицы кольца, точки следов или трубы
    #[storage(2, read_only)]
    pub extra: Handle<ShaderBuffer>,
    pub layer: Layer,
}
impl From<&FxLook> for Layer {
    fn from(m: &FxLook) -> Layer {
        m.layer
    }
}
impl Material for FxLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/fx.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/fx.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        match self.layer {
            Layer::Leaves | Layer::Wings | Layer::Cranes => AlphaMode::Opaque,
            Layer::Halo | Layer::Glow | Layer::Lights => AlphaMode::Add,
            _ => AlphaMode::Blend,
        }
    }
    fn depth_bias(&self) -> f32 {
        self.layer.about().1 * ORDER
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Spec {
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], &[key.bind_group_data.about().0], None)
    }
}

/// Провода и тросы.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WireLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
}
impl Material for WireLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/wire.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/wire.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], &[], None)
    }
}

/// Обводка в редакторе карты: видна сквозь всё.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct MarkLook {
    #[storage(0, read_only)]
    pub world: Handle<ShaderBuffer>,
}
impl Material for MarkLook {
    fn vertex_shader() -> ShaderRef {
        "shaders/mark.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/mark.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn depth_bias(&self) -> f32 {
        10.0 * ORDER
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Spec {
        if let Some(z) = &mut d.depth_stencil {
            (z.depth_compare, z.depth_write_enabled) = (Some(CompareFunction::Always), Some(false));
        }
        shape(d, layout, &[Mesh::ATTRIBUTE_POSITION], &[], None)
    }
}

/// Прозрачное рисуется по порядку, а не только от дальнего к ближнему: шаг больше любой дальности.
const ORDER: f32 = 20000.0;

// ---- картинки с уменьшенными копиями: Bevy сам их для PNG не делает ----

fn pixels(path: &Path, srgb: bool) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    let i = Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, srgb, ImageSampler::Default, RenderAssetUsages::MAIN_WORLD).ok()?;
    let (w, h) = (i.width(), i.height());
    let i = match i.texture_descriptor.format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => i,
        _ => i.convert(if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm })?,
    };
    Some((w, h, i.data?))
}

/// Все копии вдвое меньше предыдущей, подряд. Цвет усредняется в линейном свете, как это делает видеокарта в игре.
fn chain(w: u32, h: u32, mut top: Vec<u8>, srgb: bool, out: &mut Vec<u8>) -> u32 {
    let to = |v: u8| { let c = v as f32 / 255.0; if !srgb { c } else if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    let table: [f32; 256] = std::array::from_fn(|i| to(i as u8));
    let back = |c: f32| (if !srgb { c } else if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } * 255.0).round().clamp(0.0, 255.0) as u8;
    let (mut w, mut h, mut levels) = (w as usize, h as usize, 1);
    loop {
        out.extend_from_slice(&top);
        if w == 1 && h == 1 {
            return levels;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let (x0, y0) = (x * 2, y * 2);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                for c in 0..4 {
                    let at = |x: usize, y: usize| { let v = top[(y * w + x) * 4 + c]; if c == 3 { v as f32 / 255.0 } else { table[v as usize] } };
                    let m = (at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1)) / 4.0;
                    next[(y * nw + x) * 4 + c] = if c == 3 { (m * 255.0).round() as u8 } else { back(m) };
                }
            }
        }
        (top, w, h, levels) = (next, nw, nh, levels + 1);
    }
}

fn picture(w: u32, h: u32, layers: u32, levels: u32, data: Vec<u8>, srgb: bool, repeat: bool, anisotropy: u16) -> Image {
    let format = if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
    let mut i = Image::new_uninit(Extent3d { width: w, height: h, depth_or_array_layers: layers }, TextureDimension::D2, format, RenderAssetUsages::RENDER_WORLD);
    i.data = Some(data);
    i.texture_descriptor.mip_level_count = levels;
    let edge = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    i.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: edge,
        address_mode_v: edge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..default()
    });
    if layers > 1 {
        i.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
    }
    i
}

/// Картинка из PNG с уменьшенными копиями. Нет файла: серая точка и запись в журнал.
pub fn load(path: &Path, srgb: bool, repeat: bool, anisotropy: u16) -> Image {
    let (w, h, top) = pixels(path, srgb).unwrap_or_else(|| {
        error!("не открылась картинка {}", path.display());
        (1, 1, vec![128, 128, 128, 255])
    });
    let mut data = Vec::with_capacity(top.len() * 4 / 3 + 16);
    let levels = chain(w, h, top, srgb, &mut data);
    picture(w, h, 1, levels, data, srgb, repeat, anisotropy)
}

/// Десять плиток коры и листвы одним массивом: пять коры, пять листвы, порядок из treetex.js.
fn tree_tiles(assets: &Path) -> Image {
    let names = ["bark_spruce", "bark_pine", "bark_larch", "bark_birch", "bark_aspen", "leaf_paws", "leaf_fans", "leaf_sprigs", "leaf_leaves", "leaf_narrow"];
    let parts: Vec<(Vec<u8>, u32)> = std::thread::scope(|s| {
        let jobs: Vec<_> = names
            .iter()
            .map(|n| {
                s.spawn(move || {
                    let top = match pixels(&assets.join(format!("textures/tree/{n}.png")), false) {
                        Some((512, 512, p)) => p,
                        _ => {
                            error!("нет плитки {n}");
                            vec![128; 512 * 512 * 4]
                        }
                    };
                    let mut data = Vec::new();
                    let levels = chain(512, 512, top, false, &mut data);
                    (data, levels)
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let levels = parts[0].1;
    picture(512, 512, 10, levels, parts.into_iter().flat_map(|p| p.0).collect(), false, true, 8)
}
