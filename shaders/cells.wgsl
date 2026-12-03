@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let color = source(pos.xy * frame.sample_uv, frame.time);
    return vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0);
}
