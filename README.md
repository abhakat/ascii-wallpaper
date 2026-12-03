# asciiwall

An animated ASCII wallpaper for macOS, written in Rust and drawn on the GPU.

It ships with Hokusai's *The Great Wave off Kanagawa*: the water ripples, and every character is picked to match the shape of the print underneath it.

![The Great Wave in ASCII, original colors](docs/original-ascii.jpg)

| `source = "sunset"`, `mode = "dither"` | `mode = "smooth"` |
| --- | --- |
| ![Sunset grade in ASCII](docs/sunset-ascii.jpg) | ![The print without characters](docs/original.jpg) |

## Install

Needs macOS and a [Rust toolchain](https://rustup.rs).

```sh
cargo install --path .
asciiwall run          # start it; a ▒ appears in the menu bar
asciiwall login on     # start at every login
```

## Use

The ▒ menu has **Pause**, the three modes (**No ASCII**, **ASCII**, **ASCII + Dither**), **Set as Still Wallpaper**, **Settings…** and **Quit**.

While it runs, asciiwall also sets the macOS desktop picture to a still of the same render, so the menu bar, widgets and Mission Control match. **Set as Still Wallpaper** leaves that still in place and quits, so nothing keeps running.

## Configure

Settings live in `~/.config/asciiwall/config.toml`. The running app reloads the file as soon as it changes.

| Key | Default | What it does |
| --- | --- | --- |
| `source` | `"image"` | `image` (the picture in its own colors), `sunset` (blue water under an orange and purple sky), `flow` (generative noise), or a plugin name |
| `image` | the Great Wave | Any JPEG or PNG, for `image` and `sunset` |
| `mode` | `"ascii"` | `smooth` (no characters), `ascii` (steady ramp characters in flat areas, shaped characters at edges) or `dither` (shaped characters in every cell) |
| `ramp` | `" .:-=+*#%@"` | Flat-area characters in `ascii` mode, faintest to densest |
| `charset` | printable ASCII | Characters for edges, and for every cell in `dither` mode |
| `cell_size` | `10` | Character height in points |
| `foreground` | `"source"` | `"source"`, one `"#rrggbb"`, or a list of colors graded from faint to dense cells |
| `background` | `"#16111F"` | Color behind the characters |
| `backdrop` | `0.4` | How much of the picture shows behind each character, so colors stay true where characters are sparse |
| `invert` | `false` | `true` treats characters as dark ink, for use with a light `background` |
| `density` | `0.55` | How dense the brightest areas get; lower is calmer |
| `brightness` | `1.25` | How much character colors are lifted, without clipping |
| `fps`, `speed`, `paused` | `12`, `1.0`, `false` | Animation rate, time scale, pause |

## Command line

Agents and scripts can drive it from the shell. `set` validates before it writes, so a bad value never reaches the running app.

```sh
asciiwall get [key]              # effective config, or one value
asciiwall set <key> <value>      # e.g. asciiwall set source sunset
asciiwall sources                # built-in and plugin sources
asciiwall check <file.wgsl>      # validate a plugin without installing it
asciiwall still                  # render once and set the desktop picture
asciiwall login on|off           # start at login via launchd
```

## Plugins

A source is a WGSL function. Save it as `~/.config/asciiwall/sources/<name>.wgsl` and set `source = "<name>"`. asciiwall reloads it whenever the file changes, and a shader that fails to compile is reported and skipped rather than crashing the app.

```wgsl
fn source(uv: vec2f, t: f32) -> vec3f {
    let p = vec2f(uv.x * frame.aspect, uv.y) * 4.0;
    return vec3f(fbm(p + vec2f(t * 0.1, 0.0)));
}
```

`uv` runs from 0 to 1 across the screen, `t` is seconds scaled by `speed`, and the return value is an sRGB color. Plugins can also use `frame.aspect`, `noise(p)`, `fbm(p)`, `image(uv)` and `cover(uv)`, all defined in [`shaders/prelude.wgsl`](shaders/prelude.wgsl).

## How it works

```mermaid
flowchart LR
    cli["asciiwall set"] --> config["config.toml"]
    menu["▒ menu"] --> config
    plugin["sources/*.wgsl"] --> app
    config -->|reloaded on change| app

    subgraph app ["asciiwall run"]
        timer["timer at fps,<br/>1 Hz when hidden or paused"] --> sample
        sample["Sample pass<br/>source at 4×4 points per cell"] --> match["Match pass<br/>ramp character, or closest<br/>glyph shape at edges"]
        match --> compose["Compose pass<br/>draw the glyphs"]
        sample -.->|mode = smooth| window
        compose --> window["desktop-level window<br/>on every display"]
    end

    app -->|"asciiwall still"| desktop["macOS desktop picture"]
```

- **Sample:** the source shader runs at 4×4 points inside every character cell.
- **Match:** a cell whose 16 samples are nearly even takes one `ramp` character by brightness, so flat areas stay steady. A cell with an edge inside it is compared with a 4×4 coverage map of every glyph in `charset`, and the closest shape wins, which is why outlines come out as `/`, `_` and `'`. In `dither` mode every cell is shape-matched.
- **Compose:** glyphs are drawn from a Menlo atlas rasterized at the display's native resolution.

When windows cover the whole desktop, the display sleeps, or the wallpaper is paused, rendering stops and the timer drops to once a second.

## Cost

On an M5 Pro driving a 6K and a 5K display, it uses about 2% CPU at 12 fps. Memory is about 550 MB, almost all of it the two full-resolution frame buffers each display needs; a single laptop screen needs far less. **Set as Still Wallpaper** costs nothing after it quits.

## Credits

*The Great Wave off Kanagawa* (Katsushika Hokusai, about 1831) comes from [The Metropolitan Museum of Art](https://www.metmuseum.org/art/collection/search/45434) and is in the public domain. The title cartouche is painted out to leave open sky.

## License

MIT
