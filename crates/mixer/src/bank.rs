//! Все звуки в памяти: записи из assets/audio и то, что посчитал synth.
use crate::{node::Stereo, synth};
use serde::Deserialize;
use sputnik_core::kit::Rand;
use std::{collections::HashMap, fs, io, path::Path};

/// Записи хранятся с запасом по уровню.
const PACKED: f32 = 0.6;

#[derive(Clone, Default)]
pub struct Sound {
    /// Один или два канала.
    pub ch: Vec<Vec<f32>>,
    pub rate: f64,
}

impl Sound {
    pub fn new(ch: Vec<Vec<f32>>, rate: f64) -> Sound {
        Sound { ch, rate }
    }
    pub fn len(&self) -> usize {
        self.ch.first().map_or(0, Vec::len)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn wide(&self) -> bool {
        self.ch.len() > 1
    }
    pub fn seconds(&self) -> f64 {
        self.len() as f64 / self.rate
    }
    /// Играет с места `pos` шагом `step` отсчётов, начиная с отсчёта `from` блока. Петля после конца берёт отсчёт 0.
    /// Моно пишется только в первый канал. false: звук кончился.
    pub fn play(&self, pos: &mut f64, step: f64, lap: bool, from: usize, out: &mut Stereo) -> bool {
        let n = self.len();
        let mut end = false;
        let start = *pos;
        for (ch, out) in self.ch.iter().zip(out) {
            let mut p = start;
            for o in &mut out[from..] {
                let i = p as usize;
                if i >= n {
                    end = true;
                    break;
                }
                let next = if i + 1 < n { ch[i + 1] } else if lap { ch[0] } else { ch[i] };
                *o = ch[i] + (next - ch[i]) * (p - i as f64) as f32;
                p += step;
                if lap && p >= n as f64 {
                    p -= n as f64;
                }
            }
            *pos = p;
        }
        !end
    }
    /// Место в петле через `n` отсчётов, без звука.
    pub fn pass(&self, pos: &mut f64, step: f64, n: usize) {
        *pos = (*pos + step * n as f64) % self.len() as f64;
    }
}

/// Звуки вне банков моторов.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Snd {
    // записи: запуск, гудки, гравийка
    Start,
    Dstart,
    Kick,
    Horn,
    Vhorn,
    Bhorn,
    Gravel,
    // шумы; Stones это синтетический гравий для снега и скрежета
    White,
    Pink,
    Low,
    Stones,
    Squeal,
    Rain,
    Roof,
    River,
    Cricket,
    // природа
    Bird0,
    Bird1,
    Bird2,
    Bird3,
    Raven,
    Dog,
    Thunder0,
    Thunder1,
    // разовые
    Tick,
    Tock,
    Thump,
    Knock,
    Clunk,
    Crash,
    Wiper,
    Click,
    Hover,
    Open,
    Shutter,
    Tune,
    // инструменты радио
    Keys,
    Bass,
    Bell,
    Flute,
    Gtr,
    Pad,
    Drum,
    Rim,
    Hat,
    Brush,
}
pub const SOUNDS: usize = Snd::Brush as usize + 1;
pub const BIRDS: [Snd; 4] = [Snd::Bird0, Snd::Bird1, Snd::Bird2, Snd::Bird3];

/// Банки моторов, имена как в index.json.
pub const ENGINES: [&str; 12] = ["bmw", "jz", "vaz", "fwd", "uzam", "oka", "uaz", "v8", "diesel8", "tractor", "boxer", "jawa"];

/// Петля мотора: `rpm` обороты, на которых она записана.
pub struct Take {
    pub rpm: f64,
    pub sound: Sound,
}

pub struct Bank {
    /// По порядку ENGINES, петли по возрастанию оборотов.
    pub engines: Vec<Vec<Take>>,
    pub sounds: Vec<Sound>,
    /// Состояние генератора после синтеза: дальше им пользуется микшер.
    pub seed: u32,
}

#[derive(Deserialize)]
struct Index {
    engines: HashMap<String, Vec<Item>>,
    shots: HashMap<String, Item>,
    rings: HashMap<String, Item>,
}
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "ref", default)]
    rpm: f64,
    file: String,
    samples: usize,
}

fn bad(text: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

/// WAV, 16 бит без сжатия. Числа от -1 до 1.
pub fn wav(bytes: &[u8]) -> io::Result<Sound> {
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad("это не WAV".into()));
    }
    let (mut at, mut form) = (12, None);
    while at + 8 <= bytes.len() {
        let (id, size) = (&bytes[at..at + 4], u32_at(at + 4) as usize);
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end - body >= 16 {
            if u16_at(body) != 1 || u16_at(body + 14) != 16 {
                return Err(bad("нужен WAV без сжатия, 16 бит".into()));
            }
            form = Some((u16_at(body + 2) as usize, u32_at(body + 4) as f64));
        } else if id == b"data" {
            let Some((n, rate)) = form.filter(|f| f.0 == 1 || f.0 == 2) else { return Err(bad("WAV без описания или не моно и не стерео".into())) };
            let all: Vec<f32> = bytes[body..end].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
            return Ok(Sound::new((0..n).map(|c| all.iter().skip(c).step_by(n).copied().collect()).collect(), rate));
        }
        at = body.saturating_add(size + (size & 1));
    }
    Err(bad("в WAV нет звука".into()))
}

impl Bank {
    /// `dir`: папка assets/audio. Около секунды работы, звать в фоне.
    pub fn load(dir: &Path) -> io::Result<Bank> {
        let index: Index = serde_json::from_slice(&fs::read(dir.join("index.json"))?)?;
        let open = |i: &Item| -> io::Result<Sound> {
            let mut s = wav(&fs::read(dir.join(&i.file))?).map_err(|e| bad(format!("{}: {e}", i.file)))?;
            if s.len() != i.samples || s.len() < 2 {
                return Err(bad(format!("{}: отсчётов {}, а в index.json {}", i.file, s.len(), i.samples)));
            }
            s.ch.iter_mut().flatten().for_each(|v| *v /= PACKED);
            Ok(s)
        };
        let engines = ENGINES.iter().map(|k| {
            let l = index.engines.get(*k).filter(|l| l.len() > 1).ok_or_else(|| bad(format!("в index.json нет мотора {k}")))?;
            l.iter().map(|i| Ok(Take { rpm: i.rpm, sound: open(i)? })).collect::<io::Result<Vec<_>>>()
        });
        let engines = engines.collect::<io::Result<Vec<_>>>()?;
        let mut sounds = vec![Sound::default(); SOUNDS];
        for (list, name, id) in [
            (&index.shots, "start", Snd::Start),
            (&index.shots, "dstart", Snd::Dstart),
            (&index.shots, "kick", Snd::Kick),
            (&index.rings, "horn", Snd::Horn),
            (&index.rings, "vhorn", Snd::Vhorn),
            (&index.rings, "bhorn", Snd::Bhorn),
            (&index.rings, "gravel", Snd::Gravel),
        ] {
            sounds[id as usize] = open(list.get(name).ok_or_else(|| bad(format!("в index.json нет записи {name}")))?)?;
        }
        let mut r = Rand { key: String::new(), state: 20041224 };
        synth::fill(&mut sounds, &mut r);
        debug_assert!(sounds.iter().all(|s| !s.is_empty()));
        Ok(Bank { engines, sounds, seed: r.state })
    }
    pub fn get(&self, s: Snd) -> &Sound {
        &self.sounds[s as usize]
    }
}
