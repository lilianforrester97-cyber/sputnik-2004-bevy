//! Запечённые данные из `tools/export`: что где стоит и какие модели для этого нужны.
use serde::Deserialize;
use std::{fs, io, path::Path};

#[derive(Deserialize, Clone, Debug)]
pub struct Kind {
    /// Файл в assets/models.
    pub file: String,
    pub id: String,
    pub seed: u32,
    /// tree, bush, rock, big, prop, small.
    pub cls: String,
    /// Метры, до которых рисуются ступени 0, 1 и 2. У деревьев другие правила, см. spec-render-world.
    pub lod: [f32; 3],
    pub start: usize,
    pub count: usize,
}

#[derive(Deserialize)]
struct Head {
    count: usize,
    types: Vec<Kind>,
}

/// Матрица предмета: `T(pos) * RotY(yaw) * RotZ(pitch) * S(scale)`.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub scale: [f32; 3],
    pub pitch: f32,
    /// Множитель яркости.
    pub tint: f32,
}

pub struct Layout {
    pub kinds: Vec<Kind>,
    raw: Vec<f32>,
}

impl Layout {
    pub const FIELDS: usize = 9;

    pub fn load(assets: &Path) -> io::Result<Self> {
        let head: Head = serde_json::from_slice(&fs::read(assets.join("world/layout.json"))?)?;
        let bytes = fs::read(assets.join("world/layout.bin"))?;
        if bytes.len() != head.count * Self::FIELDS * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "layout.bin не подходит к layout.json, выгрузите мир заново"));
        }
        let raw = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        Ok(Self { kinds: head.types, raw })
    }
    pub fn len(&self) -> usize {
        self.raw.len() / Self::FIELDS
    }
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }
    pub fn places(&self, k: &Kind) -> impl Iterator<Item = Place> + '_ {
        self.raw[k.start * Self::FIELDS..(k.start + k.count) * Self::FIELDS].chunks_exact(Self::FIELDS).map(|f| Place {
            pos: [f[0], f[1], f[2]],
            yaw: f[3],
            scale: [f[4], f[5], f[6]],
            pitch: f[7],
            tint: f[8],
        })
    }
}
