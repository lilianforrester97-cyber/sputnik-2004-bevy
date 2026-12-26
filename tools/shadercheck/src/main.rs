//! Каждый файл assets/shaders/*.wesl собирается с наборами ключей из первых строк вида `// check: КЛЮЧ, КЛЮЧ=3`.
//! `// lib` в начале файла: это библиотека, отдельно не проверяется.
use std::{borrow::Cow, collections::BTreeMap, fs, path::PathBuf};
use wesl::syntax::{ModulePath, PathOrigin};

struct Files {
    assets: PathBuf,
    registry: PathBuf,
    constants: String,
}

impl Files {
    fn file(&self, m: &ModulePath) -> Option<PathBuf> {
        let rel = m.components.join("/");
        match &m.origin {
            PathOrigin::Package(p) => {
                let name = p.rsplit('/').next()?;
                let dir = self.registry.join(format!("{name}-0.20.1/src"));
                Some(dir.join(rel).with_extension("wesl"))
            }
            _ => Some(self.assets.join(rel).with_extension("wesl")),
        }
    }
}

impl wesl::Resolver for Files {
    fn resolve_source(&self, m: &ModulePath) -> Result<Cow<'_, str>, wesl::error::ResolveError> {
        // "bevy_pbr/constants": пакет, на который сослался другой пакет, важен последний
        if matches!(&m.origin, PathOrigin::Package(p) if p.rsplit('/').next() == Some("constants")) && m.components.is_empty() {
            return Ok(Cow::Borrowed(&self.constants));
        }
        let f = self.file(m).unwrap();
        fs::read_to_string(&f).map(Cow::Owned).map_err(|_| wesl::error::ResolveError::ModuleNotFound(m.clone(), format!("нет файла {}", f.display())))
    }
    fn canonical_path(&self, m: &ModulePath) -> ModulePath {
        match &m.origin {
            PathOrigin::Package(p) if p.contains('/') => ModulePath { origin: PathOrigin::Package(p.rsplit('/').next().unwrap().into()), components: m.components.clone() },
            _ => m.clone(),
        }
    }
    fn display_name(&self, m: &ModulePath) -> Option<String> {
        Some(self.file(m)?.display().to_string())
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home = std::env::var("CARGO_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap()).join(".cargo"));
    let registry = fs::read_dir(home.join("registry/src")).expect("нет registry/src").flatten().map(|d| d.path()).find(|p| p.join("bevy_pbr-0.20.1").exists()).expect("в реестре нет bevy_pbr 0.20.1");
    let only: Vec<String> = std::env::args().skip(1).collect();
    let mut list: Vec<_> = fs::read_dir(root.join("assets/shaders")).unwrap().flatten().map(|d| d.path()).filter(|p| p.extension().is_some_and(|e| e == "wesl")).collect();
    list.sort();
    let (mut good, mut bad) = (0, 0);
    for path in list {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap();
        if text.starts_with("// lib") || (!only.is_empty() && !only.contains(&name)) {
            continue;
        }
        let mut sets: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("// check:")).collect();
        if sets.is_empty() {
            sets.push("");
        }
        for set in sets {
            let mut options = wesl::CompileOptions { imports: true, condcomp: true, visibility: false, ..Default::default() };
            let mut constants = BTreeMap::new();
            // то, что Bevy ставит на настольной видеокарте всегда
            let base = "MATERIAL_BIND_GROUP=3, VERTEX_POSITIONS, VERTEX_POSITIONS_COMPRESSED, VERTEX_OUTPUT_INSTANCE_INDEX, AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3, AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6, AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_8, MAX_DIRECTIONAL_LIGHTS=10, MAX_CASCADES_PER_LIGHT=4, DIRECTIONAL_LIGHT_SHADOW_MAP_DEBUG_CASCADES=0, SHADOW_FILTER_METHOD_HARDWARE_2X2, MAX_RECT_LIGHTS=8";
            for d in base.split(',').chain(set.split(',')).map(str::trim).filter(|d| !d.is_empty()) {
                let (k, v) = d.split_once('=').unwrap_or((d, ""));
                options.features.flags.insert(k.to_string(), true.into());
                if !v.is_empty() {
                    constants.insert(k.to_string(), v.to_string());
                }
            }
            let files = Files { assets: root.join("assets"), registry: registry.clone(), constants: constants.iter().map(|(k, v)| format!("const {k} = {v};\n")).collect() };
            let module = ModulePath { origin: PathOrigin::Absolute, components: vec!["shaders".into(), name.clone()] };
            let label = format!("{name} [{}]", set.trim());
            let wgsl = match wesl::compile(&module, &options, &files) {
                Ok(c) => c.to_string(),
                Err(e) => {
                    bad += 1;
                    println!("ОШИБКА {label}\n{}", e.diagnostic().render_plain());
                    continue;
                }
            };
            if std::env::var("DUMP").is_ok() {
                fs::write(std::env::temp_dir().join(format!("{name}.wgsl")), &wgsl).unwrap();
            }
            let parsed = match naga::front::wgsl::parse_str(&wgsl) {
                Ok(m) => m,
                Err(e) => {
                    bad += 1;
                    println!("ОШИБКА {label}\n{}", e.emit_to_string(&wgsl));
                    continue;
                }
            };
            match naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&parsed) {
                Ok(info) => {
                    good += 1;
                    // что проверено: точки входа и сколько привязок каждая читает
                    let e: Vec<String> = parsed.entry_points.iter().enumerate().map(|(i, e)| format!("{} ({})", e.name, parsed.global_variables.iter().filter(|(h, _)| !info.get_entry_point(i)[*h].is_empty()).count())).collect();
                    println!("верно   {label}: {}", e.join(", "));
                }
                Err(e) => {
                    bad += 1;
                    println!("ОШИБКА {label}\n{}", e.emit_to_string(&wgsl));
                }
            }
        }
    }
    println!("шейдеров верно {good}, с ошибкой {bad}");
    std::process::exit((bad > 0) as i32);
}
