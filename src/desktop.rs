use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_foundation::{NSDictionary, NSString, NSURL};

use crate::config::{self, Config};
use crate::render::Renderer;

/// Renders `config` at `time` for every display and makes it the macOS desktop
/// picture, so the menu bar, widgets and Mission Control match the wallpaper and
/// it stays in place when asciiwall is not running.
pub fn set_desktop_pictures(
    mtm: MainThreadMarker,
    renderer: &Renderer,
    config: &Config,
    time: f32,
) -> Result<(), String> {
    let dir = config::config_dir().join("stills");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // macOS caches desktop pictures by path, so each render gets a new file name.
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();

    let mut current: Vec<PathBuf> = Vec::new();
    for (index, screen) in NSScreen::screens(mtm).iter().enumerate() {
        let frame = screen.frame();
        let scale = screen.backingScaleFactor();
        let size = [
            (frame.size.width * scale).round() as u32,
            (frame.size.height * scale).round() as u32,
        ];
        let still = renderer.render_still(size, scale, config, time);

        let path = dir.join(format!("{index}-{stamp}.png"));
        let file = fs::File::create(&path).map_err(|e| e.to_string())?;
        PngEncoder::new_with_quality(std::io::BufWriter::new(file), CompressionType::Fast, FilterType::Sub)
            .write_image(&still, size[0], size[1], image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;

        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        unsafe {
            NSWorkspace::sharedWorkspace().setDesktopImageURL_forScreen_options_error(
                &url,
                &screen,
                &NSDictionary::new(),
            )
        }
        .map_err(|e| e.localizedDescription().to_string())?;
        current.push(path);
    }

    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        if !current.contains(&entry.path()) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}
