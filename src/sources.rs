use std::fs;
use std::path::{Path, PathBuf};

use wgpu::naga;

use crate::config;

const PRELUDE: &str = include_str!("../shaders/prelude.wgsl");
const CELLS_PASS: &str = include_str!("../shaders/cells.wgsl");
const BUILT_IN: [(&str, &str); 3] = [
    ("image", include_str!("../shaders/sources/image.wgsl")),
    ("sunset", include_str!("../shaders/sources/sunset.wgsl")),
    ("flow", include_str!("../shaders/sources/flow.wgsl")),
];

pub fn names() -> Vec<String> {
    let mut names: Vec<String> = BUILT_IN.iter().map(|(name, _)| name.to_string()).collect();
    if let Ok(entries) = fs::read_dir(config::sources_dir()) {
        let mut plugins: Vec<String> = entries
            .filter_map(|entry| entry.ok()?.path().file_stem()?.to_str().map(String::from))
            .filter(|name| plugin_path(name).is_some_and(|path| path.exists()))
            .collect();
        plugins.sort();
        names.extend(plugins);
    }
    names
}

pub fn plugin_path(name: &str) -> Option<PathBuf> {
    let built_in = BUILT_IN.iter().any(|(built_in, _)| *built_in == name);
    (!built_in).then(|| config::sources_dir().join(format!("{name}.wgsl")))
}

pub fn compile(name: &str) -> Result<String, String> {
    let body = match BUILT_IN.iter().find(|(built_in, _)| *built_in == name) {
        Some((_, body)) => body.to_string(),
        None => {
            let path = plugin_path(name).expect("not a built-in source");
            fs::read_to_string(&path).map_err(|e| format!("source {name:?}: {}: {e}", path.display()))?
        }
    };
    cells_shader(&body)
}

pub fn compile_file(path: &Path) -> Result<String, String> {
    let body = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    cells_shader(&body)
}

fn cells_shader(body: &str) -> Result<String, String> {
    let wgsl = format!("{PRELUDE}\n{body}\n{CELLS_PASS}");
    let module = naga::front::wgsl::parse_str(&wgsl).map_err(|e| e.emit_to_string(&wgsl))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| e.emit_to_string(&wgsl))?;
    Ok(wgsl)
}
