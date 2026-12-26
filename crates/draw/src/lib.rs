//! Рисование на процессоре: приборы, карта вокруг машины, большая карта, надписи с обводкой. Без Bevy, проверяется картинками.
pub mod canvas;
pub mod chart;
pub mod dash;
pub mod font;
pub mod sun;
pub mod world;

pub use canvas::{Canvas, Ink, glass, hex, rgba};
pub use font::Face;
