//! Чтение своих GLB без загрузчика Bevy: тот добавляет нормали и раздувает вершины, а нам нужны плоские грани и сжатие.
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    mesh::{Indices, Mesh, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues as V, VertexFormat},
    prelude::*,
};
use serde::Deserialize;
use std::{collections::HashMap, io, path::Path};

/// Линейный цвет вершины, 8 бит на канал.
pub const COLOR8: MeshVertexAttribute = MeshVertexAttribute::new("SputnikColor", 770_204_000, VertexFormat::Unorm8x4);
/// Вид поверхности, качание на ветру, своя тень, код коры и окон.
pub const AX: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAx", 770_204_001, VertexFormat::Unorm8x4);
/// У рельефа: гладкая нормаль и доля сглаживания света.
pub const AN: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAn", 770_204_002, VertexFormat::Snorm8x4);
/// У дорог: место поперёк и вдоль, износ, край, устья.
pub const AR: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAr", 770_204_003, VertexFormat::Float32x4);
pub const AS: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAs", 770_204_004, VertexFormat::Float32x4);
/// У реки и озера: доля пути от середины к берегу.
pub const AE: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAe", 770_204_005, VertexFormat::Float32);
/// У водопадов: поперёк, вдоль, доля пути вниз, крутизна.
pub const AF: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAf", 770_204_006, VertexFormat::Float32x4);
/// Место на плитке коры и листвы, умноженное на 1024.
pub const AU: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAu", 770_204_007, VertexFormat::Sint16x2);
/// У накладок: направления ширины и длины по поверхности.
pub const ATX: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAtx", 770_204_008, VertexFormat::Float32x3);
pub const ATY: MeshVertexAttribute = MeshVertexAttribute::new("SputnikAty", 770_204_009, VertexFormat::Float32x3);

#[derive(Deserialize)]
struct Accessor {
    #[serde(rename = "bufferView")]
    view: usize,
    #[serde(rename = "componentType")]
    kind: u32,
}
#[derive(Deserialize)]
struct View {
    #[serde(rename = "byteOffset", default)]
    at: usize,
    #[serde(rename = "byteLength")]
    len: usize,
}
#[derive(Deserialize)]
pub struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
    pub material: Option<usize>,
}
#[derive(Deserialize)]
pub struct MeshHead {
    #[serde(default)]
    pub name: String,
    pub primitives: Vec<Primitive>,
}
#[derive(Deserialize)]
#[serde(default)]
pub struct Node {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub extras: serde_json::Value,
}
impl Default for Node {
    fn default() -> Self {
        Node { translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], extras: serde_json::Value::Null }
    }
}
#[derive(Deserialize)]
struct Head {
    meshes: Vec<MeshHead>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    materials: Vec<serde_json::Value>,
    accessors: Vec<Accessor>,
    #[serde(rename = "bufferViews")]
    views: Vec<View>,
}

pub struct Glb {
    head: Head,
    file: Vec<u8>,
    bin: usize,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Байты в массив чисел: порядок байт у GLB и у нас одинаковый.
trait Number: Copy {
    const SIZE: usize;
    fn read(b: &[u8]) -> Self;
}
macro_rules! number {
    ($($t:ty),*) => { $(impl Number for $t {
        const SIZE: usize = size_of::<$t>();
        fn read(b: &[u8]) -> Self { <$t>::from_le_bytes(b.try_into().unwrap()) }
    })* };
}
number!(f32, u8, i8, u16, u32);
fn list<T: Number, const N: usize>(b: &[u8]) -> Vec<[T; N]> {
    b.chunks_exact(T::SIZE * N).map(|c| std::array::from_fn(|i| T::read(&c[i * T::SIZE..(i + 1) * T::SIZE]))).collect()
}

impl Glb {
    pub fn open(path: &Path) -> io::Result<Glb> {
        let file = std::fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        if file.len() < 28 || &file[..4] != b"glTF" {
            return Err(bad(&format!("{}: это не GLB", path.display())));
        }
        let n = u32::read(&file[12..16]) as usize;
        let head = serde_json::from_slice(file.get(20..20 + n).ok_or_else(|| bad("GLB обрезан"))?)?;
        Ok(Glb { head, file, bin: 28 + n })
    }
    pub fn meshes(&self) -> &[MeshHead] {
        &self.head.meshes
    }
    /// Узел сетки: у наших файлов узлы идут в том же порядке, что и сетки.
    pub fn node(&self, mesh: usize) -> Option<&Node> {
        self.head.nodes.get(mesh)
    }
    pub fn materials(&self) -> &[serde_json::Value] {
        &self.head.materials
    }
    fn bytes(&self, accessor: usize) -> &[u8] {
        let v = &self.head.views[self.head.accessors[accessor].view];
        &self.file[self.bin + v.at..self.bin + v.at + v.len]
    }
    pub fn floats<const N: usize>(&self, p: &Primitive, name: &str) -> Option<Vec<[f32; N]>> {
        Some(list(self.bytes(*p.attributes.get(name)?)))
    }
    pub fn indices(&self, p: &Primitive) -> Option<Vec<u32>> {
        let a = p.indices?;
        Some(match self.head.accessors[a].kind {
            5123 => list::<u16, 1>(self.bytes(a)).into_iter().map(|[i]| i as u32).collect(),
            _ => list::<u32, 1>(self.bytes(a)).into_iter().map(|[i]| i).collect(),
        })
    }
    /// Собрать сетку из нужных атрибутов: (имя в файле, атрибут). Без индексов вершины берутся подряд.
    pub fn mesh(&self, p: &Primitive, want: &[(&str, MeshVertexAttribute)]) -> Option<Mesh> {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        let count = self.bytes(*p.attributes.get("POSITION")?).len() / 12;
        for (name, a) in want {
            let at = p.attributes.get(*name).map(|i| self.bytes(*i));
            let values = match (a.format, at) {
                // нет коры: место на плитке нулевое, зато набор атрибутов у всех моделей один
                (VertexFormat::Sint16x2, None) => V::Sint16x2(vec![[0; 2]; count]),
                (_, None) => return None,
                (VertexFormat::Float32, Some(b)) => V::Float32(list::<f32, 1>(b).into_iter().map(|[v]| v).collect()),
                (VertexFormat::Float32x2, Some(b)) => V::Float32x2(list(b)),
                (VertexFormat::Float32x3, Some(b)) => V::Float32x3(list(b)),
                (VertexFormat::Float32x4, Some(b)) => V::Float32x4(list(b)),
                (VertexFormat::Unorm8x4, Some(b)) => V::Unorm8x4(list(b)),
                (VertexFormat::Snorm8x4, Some(b)) => V::Snorm8x4(list(b)),
                (VertexFormat::Sint16x2, Some(b)) => V::Sint16x2(list::<f32, 2>(b).into_iter().map(|uv| uv.map(|v| (v * 1024.0).round().clamp(-32768.0, 32767.0) as i16)).collect()),
                _ => return None,
            };
            m.insert_attribute(*a, values);
        }
        if let Some(i) = self.indices(p) {
            m.insert_indices(short(i, count));
        }
        Some(m)
    }
}

/// 16-битные индексы, где хватает.
pub fn short(i: Vec<u32>, vertices: usize) -> Indices {
    if vertices < 65536 { Indices::U16(i.into_iter().map(|v| v as u16).collect()) } else { Indices::U32(i) }
}

/// Коробка вершин с запасом: ветер сдвигает вершины, а отсечение о нём не знает.
pub fn bounds(p: &[[f32; 3]], more: f32) -> Aabb {
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for v in p {
        lo = lo.min(Vec3::from_array(*v));
        hi = hi.max(Vec3::from_array(*v));
    }
    Aabb::from_min_max(lo - more, hi + more)
}
