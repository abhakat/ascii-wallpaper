const SUB: u32 = 4u;

struct Style {
    cell: vec2f,
    glyph_count: f32,
    use_source_color: f32,
    background: vec3f,
    invert: f32,
    density: f32,
    brightness: f32,
    ramp_count: f32,
    shape_every_cell: f32,
    backdrop: f32,
    ink: array<vec4f, 32>,
}

@group(0) @binding(0) var<uniform> style: Style;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}
