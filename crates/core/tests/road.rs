//! Полотно тракта: `drive()` из игры на асфальте равно `Road::at()`.
use serde_json::Value;
use sputnik_core::road::Road;
use std::path::PathBuf;

#[test]
fn road_surface_matches() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets = here.join("../../assets");
    if !assets.join("world/roads.json").exists() {
        eprintln!("roads.json не выгружен, проверка пропущена");
        return;
    }
    let roads = Road::load_all(&assets).unwrap();
    let golden: Value = serde_json::from_slice(&std::fs::read(here.join("tests/golden/map.json")).unwrap()).unwrap();
    let mut seen = 0;
    for p in golden["drive"].as_array().unwrap() {
        // [x, z, высота, покрытие, поперёк, вдоль, дорога]. Тракт главный: на стыках уступают ему
        let across = p[4].as_f64().unwrap();
        if p[6].as_str() != Some("trakt") || p[3].as_str() != Some("asphalt") || across.abs() > 3.6 {
            continue;
        }
        let (ours, game) = (roads[0].at(p[5].as_f64().unwrap(), across).pos[1], p[2].as_f64().unwrap());
        assert!((ours - game).abs() < 2e-3, "s {} d {across}: Rust {ours}, игра {game}", p[5]);
        seen += 1;
    }
    assert!(seen > 10, "проверено точек: {seen}");
}
