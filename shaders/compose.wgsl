@group(0) @binding(1) var matched: texture_2d<f32>;
@group(0) @binding(2) var atlas: texture_2d<f32>;

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let cell = vec2u(pos.xy / style.cell);
    let found = textureLoad(matched, min(cell, textureDimensions(matched) - 1u), 0);
    let glyph = u32(found.a * 255.0 + 0.5);
    let inner = min(vec2u(pos.xy - vec2f(cell) * style.cell), vec2u(style.cell) - 1u);
    let coverage = textureLoad(atlas, vec2u(glyph * u32(style.cell.x) + inner.x, inner.y), 0).r;
    let behind = mix(style.background, found.rgb, style.backdrop);
    return vec4f(mix(behind, found.rgb, coverage), 1.0);
}
