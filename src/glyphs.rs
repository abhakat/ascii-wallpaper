use fontdue::{Font, FontSettings};

const FONT_PATH: &str = "/System/Library/Fonts/Menlo.ttc";

pub const SUB: u32 = 4;

/// Menlo leaves empty space above capitals and below the baseline, which shows
/// up as dark stripes between rows. Drawing glyphs larger than the line height
/// trims that space (and the tips of descenders) so rows sit closer together.
const GLYPH_FILL: f32 = 0.86;

pub struct GlyphAtlas {
    pub cell_width: u32,
    pub cell_height: u32,
    pub count: u32,
    pub coverage: Vec<u8>,
    pub shapes: Vec<u8>,
}

pub fn rasterize(charset: &str, cell_height: u32) -> GlyphAtlas {
    let bytes = std::fs::read(FONT_PATH).expect("Menlo ships with macOS");
    let font = Font::from_bytes(bytes, FontSettings::default()).expect("Menlo parses");

    let unit = font.horizontal_line_metrics(1.0).expect("Menlo has horizontal metrics");
    let px = cell_height as f32 / ((unit.ascent - unit.descent) * GLYPH_FILL);
    let overflow = (unit.ascent - unit.descent) * px - cell_height as f32;
    let baseline = (unit.ascent * px - overflow / 2.0).round() as i32;
    let cell_width = (font.metrics('M', px).advance_width.round() as u32).max(1);

    let chars: Vec<char> = charset.chars().collect();
    let atlas_width = cell_width * chars.len() as u32;
    let mut coverage = vec![0u8; (atlas_width * cell_height) as usize];

    for (index, ch) in chars.iter().enumerate() {
        let (metrics, bitmap) = font.rasterize(*ch, px);
        let left = index as i32 * cell_width as i32 + metrics.xmin;
        let top = baseline - (metrics.height as i32 + metrics.ymin);
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let (x, y) = (left + col as i32, top + row as i32);
                let cell_x = x - index as i32 * cell_width as i32;
                if cell_x < 0 || cell_x >= cell_width as i32 || y < 0 || y >= cell_height as i32 {
                    continue;
                }
                coverage[(y as u32 * atlas_width + x as u32) as usize] = bitmap[row * metrics.width + col];
            }
        }
    }

    let shapes = shapes(&coverage, atlas_width, cell_width, cell_height, chars.len() as u32);
    GlyphAtlas {
        cell_width,
        cell_height,
        count: chars.len() as u32,
        coverage,
        shapes,
    }
}

/// Averages each glyph over a SUB x SUB grid, scaled so the inkiest block of any
/// glyph reads as full density. The match pass compares cells against these.
fn shapes(coverage: &[u8], atlas_width: u32, cell_width: u32, cell_height: u32, count: u32) -> Vec<u8> {
    let mut sums = vec![0f32; (count * SUB * SUB) as usize];
    for glyph in 0..count {
        for y in 0..cell_height {
            for x in 0..cell_width {
                let block = (y * SUB / cell_height) * SUB + x * SUB / cell_width;
                let value = coverage[(y * atlas_width + glyph * cell_width + x) as usize];
                sums[(glyph * SUB * SUB + block) as usize] += f32::from(value);
            }
        }
    }
    let max = sums.iter().copied().fold(1.0, f32::max);
    let mut shapes = vec![0u8; sums.len()];
    for glyph in 0..count {
        for block in 0..SUB * SUB {
            let (bx, by) = (block % SUB, block / SUB);
            let value = sums[(glyph * SUB * SUB + block) as usize] / max;
            shapes[(by * count * SUB + glyph * SUB + bx) as usize] = (value * 255.0).round() as u8;
        }
    }
    shapes
}
