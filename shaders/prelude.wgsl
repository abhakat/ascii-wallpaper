struct Frame {
    sample_uv: vec2f,
    image_size: vec2f,
    time: f32,
    aspect: f32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var image_texture: texture_2d<f32>;
@group(0) @binding(2) var image_sampler: sampler;

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2f(1.0, 0.0)), u.x),
        mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn fbm(p: vec2f) -> f32 {
    var value = 0.0;
    var amplitude = 0.5;
    var q = p;
    for (var i = 0; i < 5; i++) {
        value += amplitude * noise(q);
        q = q * 2.03 + vec2f(17.0, 9.0);
        amplitude *= 0.5;
    }
    return value;
}

fn cover(uv: vec2f) -> vec2f {
    let image_aspect = frame.image_size.x / frame.image_size.y;
    var p = uv - 0.5;
    if frame.aspect > image_aspect {
        p.y *= image_aspect / frame.aspect;
    } else {
        p.x *= frame.aspect / image_aspect;
    }
    return p + 0.5;
}

fn image(uv: vec2f) -> vec3f {
    return textureSampleLevel(image_texture, image_sampler, cover(uv), 0.0).rgb;
}
