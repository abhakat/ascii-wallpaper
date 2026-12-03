const EDGE_VARIANCE = 0.008;

@group(0) @binding(1) var samples: texture_2d<f32>;
@group(0) @binding(2) var shapes: texture_2d<f32>;

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let cell = vec2u(pos.xy);
    var density: array<f32, 16>;
    var ink_sum = vec3f(0.0);
    var ink_weight = 0.0;
    var total = 0.0;
    var total_squared = 0.0;
    for (var i = 0u; i < SUB * SUB; i++) {
        let color = textureLoad(samples, cell * SUB + vec2u(i % SUB, i / SUB), 0).rgb;
        let brightness = dot(color, vec3f(0.2126, 0.7152, 0.0722));
        let d = select(brightness, 1.0 - brightness, style.invert > 0.5) * style.density;
        density[i] = d;
        ink_sum += color * (d + 0.02);
        ink_weight += d + 0.02;
        total += d;
        total_squared += d * d;
    }

    // In ascii mode a cell with no edge inside it takes one ramp character by
    // brightness, so flat areas read as steady tone instead of mixed glyphs.
    let average = total / f32(SUB * SUB);
    let variance = total_squared / f32(SUB * SUB) - average * average;
    let flat = style.shape_every_cell < 0.5 && variance < EDGE_VARIANCE;
    let ramp_level = round(clamp(average, 0.0, 1.0) * (style.ramp_count - 1.0));

    var best = u32(style.glyph_count + ramp_level);
    var best_error = 1e9;
    for (var glyph = 0u; glyph < select(u32(style.glyph_count), 0u, flat); glyph++) {
        var error = 0.0;
        for (var i = 0u; i < SUB * SUB; i++) {
            let diff = density[i] - textureLoad(shapes, vec2u(glyph * SUB + i % SUB, i / SUB), 0).r;
            error += diff * diff;
        }
        if error < best_error {
            best_error = error;
            best = glyph;
        }
    }

    let mean = total / f32(SUB * SUB) / style.density;
    let graded = style.ink[u32(round(clamp(mean, 0.0, 1.0) * 31.0))].rgb;
    // A glyph only covers part of its cell, so on a dark background the cell
    // reads darker than the picture. Brighten by up to `brightness`, stopping
    // before any channel clips so the hue and saturation stay intact.
    let color = ink_sum / ink_weight;
    let gain = min(style.brightness, 1.0 / max(max(color.r, color.g), max(color.b, 1e-3)));
    let lifted = select(color * gain, color, style.invert > 0.5);
    let ink = select(graded, lifted, style.use_source_color > 0.5);
    return vec4f(ink, f32(best) / 255.0);
}
