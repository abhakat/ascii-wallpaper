use std::path::PathBuf;
use std::{env, fs};

use serde::Deserialize;

use crate::color::Rgb;

const DEFAULT_CONFIG: &str = include_str!("../config.default.toml");
pub const MAX_CHARSET_LEN: usize = 128;
pub const MAX_RAMP_LEN: usize = 32;
pub const INK_LEVELS: usize = 32;

#[derive(Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub source: String,
    pub image: Option<String>,
    pub mode: Mode,
    pub charset: String,
    pub ramp: String,
    pub cell_size: f32,
    pub foreground: Ink,
    pub background: Rgb,
    pub backdrop: f32,
    pub invert: bool,
    pub density: f32,
    pub brightness: f32,
    pub fps: f64,
    pub speed: f32,
    pub paused: bool,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Smooth,
    Ascii,
    Dither,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(try_from = "InkSpec")]
pub enum Ink {
    Source,
    Gradient(Vec<Rgb>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum InkSpec {
    One(String),
    Many(Vec<String>),
}

impl TryFrom<InkSpec> for Ink {
    type Error = String;

    fn try_from(spec: InkSpec) -> Result<Self, String> {
        match spec {
            InkSpec::One(text) if text == "source" => Ok(Ink::Source),
            InkSpec::One(text) => Ok(Ink::Gradient(vec![Rgb::try_from(text)?])),
            InkSpec::Many(stops) if stops.is_empty() => Err("foreground needs at least one color".into()),
            InkSpec::Many(stops) => stops
                .into_iter()
                .map(Rgb::try_from)
                .collect::<Result<_, _>>()
                .map(Ink::Gradient),
        }
    }
}

impl Config {
    pub fn load() -> Result<Config, String> {
        ensure_files()?;
        let text = fs::read_to_string(config_path()).map_err(|e| e.to_string())?;
        Config::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        let config: Config = effective_table(text)?.try_into().map_err(|e| e.to_string())?;
        if !(2..=MAX_CHARSET_LEN).contains(&config.charset.chars().count()) {
            return Err(format!("charset needs 2 to {MAX_CHARSET_LEN} characters"));
        }
        if !(2..=MAX_RAMP_LEN).contains(&config.ramp.chars().count()) {
            return Err(format!("ramp needs 2 to {MAX_RAMP_LEN} characters"));
        }
        if !(4.0..=96.0).contains(&config.cell_size) {
            return Err("cell_size must be between 4 and 96".into());
        }
        if !(0.0..=1.0).contains(&config.backdrop) {
            return Err("backdrop must be between 0 and 1".into());
        }
        if !(0.1..=1.0).contains(&config.density) {
            return Err("density must be between 0.1 and 1".into());
        }
        if !(0.5..=3.0).contains(&config.brightness) {
            return Err("brightness must be between 0.5 and 3".into());
        }
        if !(1.0..=60.0).contains(&config.fps) {
            return Err("fps must be between 1 and 60".into());
        }
        Ok(config)
    }

    pub fn image_path(&self) -> Option<PathBuf> {
        let image = self.image.as_deref().filter(|image| !image.is_empty())?;
        Some(match image.strip_prefix("~/") {
            Some(rest) => home().join(rest),
            None => PathBuf::from(image),
        })
    }
}

pub fn effective_table(text: &str) -> Result<toml::Table, String> {
    let mut table: toml::Table = DEFAULT_CONFIG.parse().expect("default config is valid TOML");
    let user: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    table.extend(user);
    Ok(table)
}

pub fn read_text() -> Result<String, String> {
    ensure_files()?;
    fs::read_to_string(config_path()).map_err(|e| e.to_string())
}

pub fn with_value(text: &str, key: &str, value: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{e}"))?;
    let value = value
        .parse::<toml_edit::Value>()
        .unwrap_or_else(|_| toml_edit::Value::from(value));
    doc[key] = toml_edit::Item::Value(value);
    Ok(doc.to_string())
}

pub fn write_text(text: &str) -> Result<(), String> {
    fs::write(config_path(), text).map_err(|e| e.to_string())
}

pub fn config_dir() -> PathBuf {
    home().join(".config/asciiwall")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn sources_dir() -> PathBuf {
    config_dir().join("sources")
}

pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").expect("HOME is set"))
}

fn ensure_files() -> Result<(), String> {
    fs::create_dir_all(sources_dir()).map_err(|e| e.to_string())?;
    if !config_path().exists() {
        write_text(DEFAULT_CONFIG)?;
    }
    Ok(())
}
