mod app;
mod color;
mod config;
mod desktop;
mod glyphs;
mod login;
mod render;
mod sources;

use std::path::Path;
use std::process::ExitCode;

use config::Config;

const USAGE: &str = "\
asciiwall: an animated ASCII dither wallpaper for macOS

usage:
  asciiwall run                 start the wallpaper and menu bar icon
  asciiwall still               render once and set it as the macOS desktop picture
  asciiwall get [key]           print the effective config, or one value
  asciiwall set <key> <value>   change a config value (the running app reloads it)
  asciiwall sources             list built-in and plugin sources
  asciiwall check <file.wgsl>   validate a source plugin without installing it
  asciiwall login on|off        start at login (launchd)

config:  ~/.config/asciiwall/config.toml
plugins: ~/.config/asciiwall/sources/<name>.wgsl
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["run"] => app::run(),
        ["still"] => app::still(),
        ["get"] => get(None),
        ["get", key] => get(Some(key)),
        ["set", key, value] => set(key, value),
        ["sources"] => {
            sources::names().iter().for_each(|name| println!("{name}"));
            Ok(())
        }
        ["check", path] => sources::compile_file(Path::new(path)).map(|_| println!("ok")),
        ["login", "on"] => login::enable(),
        ["login", "off"] => login::disable(),
        _ => {
            print!("{USAGE}");
            return if args.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            };
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("asciiwall: {e}");
            ExitCode::FAILURE
        }
    }
}

fn get(key: Option<&str>) -> Result<(), String> {
    let table = config::effective_table(&config::read_text()?)?;
    match key {
        None => print!("{}", toml::to_string(&table).map_err(|e| e.to_string())?),
        Some(key) => println!("{}", table.get(key).ok_or_else(|| format!("unknown key {key:?}"))?),
    }
    Ok(())
}

pub fn set(key: &str, value: &str) -> Result<(), String> {
    let text = config::with_value(&config::read_text()?, key, value)?;
    let config = Config::parse(&text)?;
    sources::compile(&config.source)?;
    if let Some(image) = config.image_path().filter(|path| !path.is_file()) {
        return Err(format!("image {} does not exist", image.display()));
    }
    config::write_text(&text)
}
