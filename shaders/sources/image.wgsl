fn source(uv: vec2f, t: f32) -> vec3f {
    let still = image(uv);
    let water = smoothstep(0.03, 0.15, still.b - still.r);
    let p = vec2f(uv.x * frame.aspect, uv.y) * 7.0;
    let flow = vec2f(fbm(p + vec2f(t * 0.18, 0.0)), fbm(p + vec2f(3.1, -t * 0.14))) - 0.5;
    return image(uv + flow * 0.014 * water);
}
