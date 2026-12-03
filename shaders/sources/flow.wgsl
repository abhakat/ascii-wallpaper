fn source(uv: vec2f, t: f32) -> vec3f {
    let p = vec2f(uv.x * frame.aspect, uv.y) * 2.5;
    let warp = vec2f(fbm(p + vec2f(0.0, t * 0.05)), fbm(p + vec2f(5.2, 1.3) - t * 0.04));
    let v = smoothstep(0.25, 0.8, fbm(p + 2.0 * warp + t * 0.02));
    return mix(vec3f(0.05, 0.12, 0.3), vec3f(1.0, 0.8, 0.55), v);
}
