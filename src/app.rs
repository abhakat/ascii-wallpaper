use std::cell::{Cell, RefCell};
use std::fs::File;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Instant, SystemTime};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidChangeScreenParametersNotification,
    NSBackingStoreType, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem, NSScreen,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWindow, NSWindowCollectionBehavior,
    NSWindowOcclusionState, NSWindowStyleMask,
};
use objc2_foundation::{NSDate, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSString, NSTimer};
use objc2_quartz_core::CAMetalLayer;

use crate::config::{self, Config, Mode};
use crate::desktop;
use crate::render::{Display, Renderer};
use crate::sources;

const IDLE_INTERVAL_SECS: f64 = 1.0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}
const DESKTOP_WINDOW_LEVEL_KEY: i32 = 2;

pub fn run() -> Result<(), String> {
    let _lock = single_instance_lock()?;
    let mtm = MainThreadMarker::new().expect("asciiwall runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let actions = MenuActions::new(mtm);
    let (_status_item, menu_items) = status_item(mtm, &actions);
    let wallpaper = Rc::new(RefCell::new(Wallpaper::new(mtm, actions, menu_items)));

    let on_screens_changed = {
        let wallpaper = wallpaper.clone();
        RcBlock::new(move |_: NonNull<NSNotification>| wallpaper.borrow_mut().screens_changed = true)
    };
    let _observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
            None,
            &on_screens_changed,
        )
    };

    let on_tick = RcBlock::new(move |timer: NonNull<NSTimer>| {
        let next = wallpaper.borrow_mut().tick();
        unsafe { timer.as_ref() }.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(next));
    });
    let _timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, true, &on_tick) };

    app.run();
    Ok(())
}

pub fn still() -> Result<(), String> {
    let mtm = MainThreadMarker::new().expect("asciiwall runs on the main thread");
    NSApplication::sharedApplication(mtm);
    let config = Config::load()?;
    let mut renderer = Renderer::new(&sources::compile(&config.source)?);
    renderer.set_image(config.image_path().as_deref())?;
    desktop::set_desktop_pictures(mtm, &renderer, &config, 0.0)?;
    println!("desktop picture set; quit the running asciiwall, if any, to see it");
    Ok(())
}

struct Wallpaper {
    mtm: MainThreadMarker,
    renderer: Renderer,
    screens: Vec<Screen>,
    config: Config,
    stamps: Stamps,
    time: f32,
    last_tick: Instant,
    needs_frame: bool,
    screens_changed: bool,
    actions: Retained<MenuActions>,
    menu_items: MenuItems,
    still_process: Option<std::process::Child>,
}

struct Screen {
    display: Display,
    window: Retained<NSWindow>,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.window.close();
    }
}

#[derive(PartialEq)]
struct Stamps {
    config: Option<SystemTime>,
    plugin: Option<SystemTime>,
}

impl Stamps {
    fn read(source: &str) -> Stamps {
        let modified = |path: PathBuf| path.metadata().and_then(|m| m.modified()).ok();
        Stamps {
            config: modified(config::config_path()),
            plugin: sources::plugin_path(source).and_then(modified),
        }
    }
}

impl Wallpaper {
    fn new(mtm: MainThreadMarker, actions: Retained<MenuActions>, menu_items: MenuItems) -> Wallpaper {
        let config = Config::load().unwrap_or_else(|e| {
            log(&format!("config: {e}; using defaults"));
            Config::parse("").expect("default config is valid")
        });
        let cells_wgsl = sources::compile(&config.source).unwrap_or_else(|e| {
            log(&format!("source {:?}: {e}; using flow", config.source));
            sources::compile("flow").expect("built-in flow source compiles")
        });
        let mut renderer = Renderer::new(&cells_wgsl);
        if let Err(e) = renderer.set_image(config.image_path().as_deref()) {
            log(&format!("image: {e}"));
        }
        let wallpaper = Wallpaper {
            mtm,
            renderer,
            screens: Vec::new(),
            stamps: Stamps::read(&config.source),
            config,
            time: 0.0,
            last_tick: Instant::now(),
            needs_frame: true,
            screens_changed: true,
            actions,
            menu_items,
            still_process: None,
        };
        wallpaper.update_menu();
        wallpaper
    }

    fn tick(&mut self) -> f64 {
        if self.actions.ivars().get() {
            if let Some(still) = &mut self.still_process {
                let _ = still.wait();
            }
            NSApplication::sharedApplication(self.mtm).terminate(None);
        }
        if Stamps::read(&self.config.source) != self.stamps {
            self.reload();
        }
        if self.screens_changed {
            self.rebuild_screens();
        }

        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_secs_f32().min(0.25);
        self.last_tick = now;

        let animating = !self.config.paused && self.screens.iter().any(|s| s.is_visible());
        if !animating && !self.needs_frame {
            return IDLE_INTERVAL_SECS;
        }
        if animating {
            self.time += elapsed * self.config.speed;
        }
        for screen in &self.screens {
            self.renderer.render(&screen.display, self.time);
        }
        self.needs_frame = false;
        if animating {
            1.0 / self.config.fps
        } else {
            IDLE_INTERVAL_SECS
        }
    }

    fn reload(&mut self) {
        let config = match Config::load() {
            Ok(config) => config,
            Err(e) => {
                log(&format!("config: {e}; keeping the previous config"));
                self.stamps = Stamps::read(&self.config.source);
                return;
            }
        };
        match sources::compile(&config.source) {
            Ok(cells_wgsl) => self.renderer.set_source(&cells_wgsl),
            Err(e) => log(&format!("source {:?}: {e}; keeping the previous source", config.source)),
        }
        if config.image != self.config.image
            && let Err(e) = self.renderer.set_image(config.image_path().as_deref())
        {
            log(&format!("image: {e}"));
        }
        for screen in &mut self.screens {
            self.renderer.restyle(&mut screen.display, &config);
        }
        self.stamps = Stamps::read(&config.source);
        self.config = config;
        self.needs_frame = true;
        self.update_menu();
        self.sync_desktop_pictures();
    }

    /// Runs `asciiwall still` in a child process: each still is tens of megabytes,
    /// and macOS keeps freed pages charged to the process that allocated them.
    fn sync_desktop_pictures(&mut self) {
        if let Some(mut previous) = self.still_process.take() {
            let _ = previous.kill();
            let _ = previous.wait();
        }
        let spawned = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .arg("still")
                .stdout(std::process::Stdio::null())
                .spawn()
        });
        match spawned {
            Ok(child) => self.still_process = Some(child),
            Err(e) => log(&format!("desktop picture: {e}")),
        }
    }

    fn rebuild_screens(&mut self) {
        self.screens.clear();
        for ns_screen in NSScreen::screens(self.mtm) {
            let frame = ns_screen.frame();
            let scale = ns_screen.backingScaleFactor();
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(self.mtm),
                    frame,
                    NSWindowStyleMask::Borderless,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setLevel(unsafe { CGWindowLevelForKey(DESKTOP_WINDOW_LEVEL_KEY) } as isize);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            window.setIgnoresMouseEvents(true);
            window.setBackgroundColor(Some(&NSColor::blackColor()));
            window.setFrame_display(frame, false);
            window.orderFront(None);

            let view = window.contentView().expect("a borderless window has a content view");
            let layer = CAMetalLayer::new();
            layer.setContentsScale(scale);
            layer.setOpaque(true);
            view.setLayer(Some(&layer));
            view.setWantsLayer(true);
            let size = [
                (frame.size.width * scale).round() as u32,
                (frame.size.height * scale).round() as u32,
            ];
            let display = unsafe {
                self.renderer
                    .create_display(NonNull::from(&*view).cast(), size, scale, &self.config)
            };
            self.screens.push(Screen { display, window });
        }
        self.screens_changed = false;
        self.needs_frame = true;
        self.sync_desktop_pictures();
    }

    fn update_menu(&self) {
        let title = if self.config.paused { "Resume" } else { "Pause" };
        self.menu_items.pause.setTitle(&NSString::from_str(title));
        for (item, mode) in [
            (&self.menu_items.smooth, Mode::Smooth),
            (&self.menu_items.ascii, Mode::Ascii),
            (&self.menu_items.dither, Mode::Dither),
        ] {
            item.setState(if self.config.mode == mode {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
    }
}

impl Screen {
    fn is_visible(&self) -> bool {
        self.window.occlusionState().contains(NSWindowOcclusionState::Visible)
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AsciiwallMenuActions"]
    #[ivars = Cell<bool>]
    struct MenuActions;

    impl MenuActions {
        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _sender: Option<&AnyObject>) {
            let paused = Config::load().map(|c| c.paused).unwrap_or(false);
            if let Err(e) = crate::set("paused", if paused { "false" } else { "true" }) {
                log(&format!("pause: {e}"));
            }
        }

        #[unsafe(method(setModeSmooth:))]
        fn set_mode_smooth(&self, _sender: Option<&AnyObject>) {
            set_mode("smooth");
        }

        #[unsafe(method(setModeAscii:))]
        fn set_mode_ascii(&self, _sender: Option<&AnyObject>) {
            set_mode("ascii");
        }

        #[unsafe(method(setModeDither:))]
        fn set_mode_dither(&self, _sender: Option<&AnyObject>) {
            set_mode("dither");
        }

        #[unsafe(method(setStill:))]
        fn set_still(&self, _sender: Option<&AnyObject>) {
            self.ivars().set(true);
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            if let Err(e) = Command::new("open").arg("-t").arg(config::config_path()).spawn() {
                log(&format!("settings: {e}"));
            }
        }
    }

    unsafe impl NSObjectProtocol for MenuActions {}
);

impl MenuActions {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(false));
        unsafe { msg_send![super(this), init] }
    }
}

struct MenuItems {
    pause: Retained<NSMenuItem>,
    smooth: Retained<NSMenuItem>,
    ascii: Retained<NSMenuItem>,
    dither: Retained<NSMenuItem>,
}

fn status_item(mtm: MainThreadMarker, actions: &MenuActions) -> (Retained<NSStatusItem>, MenuItems) {
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = item.button(mtm) {
        button.setTitle(&NSString::from_str("▒"));
    }
    let menu = NSMenu::new(mtm);
    let entry = |title: &str, action, key: &str, target: Option<&AnyObject>| {
        let entry = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        unsafe { entry.setTarget(target) };
        menu.addItem(&entry);
        entry
    };
    let pause = entry("Pause", sel!(togglePause:), "", Some(actions));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let smooth = entry("No ASCII", sel!(setModeSmooth:), "", Some(actions));
    let ascii = entry("ASCII", sel!(setModeAscii:), "", Some(actions));
    let dither = entry("ASCII + Dither", sel!(setModeDither:), "", Some(actions));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    entry("Set as Still Wallpaper", sel!(setStill:), "", Some(actions));
    entry("Settings…", sel!(openSettings:), ",", Some(actions));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    entry("Quit", sel!(terminate:), "q", None);
    item.setMenu(Some(&menu));
    (
        item,
        MenuItems {
            pause,
            smooth,
            ascii,
            dither,
        },
    )
}

fn set_mode(mode: &str) {
    if let Err(e) = crate::set("mode", &format!("\"{mode}\"")) {
        log(&format!("mode: {e}"));
    }
}

fn single_instance_lock() -> Result<File, String> {
    let path = config::config_dir().join("run.lock");
    std::fs::create_dir_all(config::config_dir()).map_err(|e| e.to_string())?;
    let file = File::create(&path).map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|_| "asciiwall is already running".to_string())?;
    Ok(file)
}

fn log(message: &str) {
    eprintln!("asciiwall: {message}");
}
