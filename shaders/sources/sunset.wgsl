const INDIGO = vec3f(0.16, 0.2, 0.48);
const TEAL = vec3f(0.18, 0.55, 0.72);
const GLINT = vec3f(0.96, 0.8, 0.72);

fn sunset(height: f32) -> vec3f {
    let stops = array<vec3f, 5>(
        vec3f(0.4, 0.16, 0.42),
        vec3f(0.76, 0.24, 0.42),
        vec3f(0.95, 0.38, 0.25),
        vec3f(1.0, 0.58, 0.24),
        vec3f(1.0, 0.8, 0.45),
    );
    let x = clamp(height, 0.0, 1.0) * 4.0;
    let i = u32(min(floor(x), 3.0));
    return mix(stops[i], stops[i + 1u], smoothstep(0.0, 1.0, x - f32(i)));
}

fn source(uv: vec2f, t: f32) -> vec3f {
    let still = image(uv);
    let water = smoothstep(0.03, 0.15, still.b - still.r);
    let p = vec2f(uv.x * frame.aspect, uv.y) * 7.0;
    let flow = vec2f(fbm(p + vec2f(t * 0.18, 0.0)), fbm(p + vec2f(3.1, -t * 0.14))) - 0.5;
    let print = image(uv + flow * 0.014 * water);

    let brightness = dot(print, vec3f(0.2126, 0.7152, 0.0722));
    let warmth = print.r - print.b;
    let saturation = max(print.r, max(print.g, print.b)) - min(print.r, min(print.g, print.b));
    let horizon = 0.72;
    let height = cover(uv).y;
    let above_horizon = 1.0 - smoothstep(horizon - 0.02, horizon + 0.03, height);
    let sky = above_horizon * max(smoothstep(0.06, 0.16, warmth), (1.0 - smoothstep(0.06, 0.12, saturation)) * (1.0 - smoothstep(0.78, 0.9, brightness)));

    let sea = mix(mix(INDIGO, TEAL, smoothstep(0.1, 0.55, brightness)), GLINT, smoothstep(0.6, 0.95, brightness));
    let glow = sunset(height / horizon) * mix(0.9, 1.15, brightness);
    return mix(sea, glow, sky * (1.0 - water));
}
