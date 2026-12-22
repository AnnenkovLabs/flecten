// Shared by every shader: globals, noise, the one colour function from heat, the burn.

struct Globals { size: vec2<f32>, px: f32, time: f32 };
struct Inst { v: array<vec4<f32>, 12> };

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> insts: array<Inst>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

const PI: f32 = 3.14159265;
const TAU: f32 = 6.2831853;

fn hex(c: u32) -> vec3<f32> {
    return vec3<f32>(f32((c >> 16u) & 255u), f32((c >> 8u) & 255u), f32(c & 255u)) / 255.0;
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// Gradient noise, 0..1 around 0.5.
fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = dot(hash22(i) * 2.0 - 1.0, f);
    let b = dot(hash22(i + vec2<f32>(1.0, 0.0)) * 2.0 - 1.0, f - vec2<f32>(1.0, 0.0));
    let c = dot(hash22(i + vec2<f32>(0.0, 1.0)) * 2.0 - 1.0, f - vec2<f32>(0.0, 1.0));
    let d = dot(hash22(i + vec2<f32>(1.0, 1.0)) * 2.0 - 1.0, f - vec2<f32>(1.0, 1.0));
    return 0.5 + 0.95 * mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        s += a * (gnoise(q) - 0.5);
        q = vec2<f32>(q.x * 0.8 - q.y * 0.6, q.x * 0.6 + q.y * 0.8) * 2.03 + 11.7;
        a *= 0.5;
    }
    return 0.5 + s * 1.5;
}

fn cov(d: f32) -> f32 {
    return clamp(0.5 - d / g.px, 0.0, 1.0);
}

fn over(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return a + b * (1.0 - a.a);
}

// Heat to colour: coal, ember, flame, gold, white. `blue` slides the whole ramp to gas blue.
fn fire_rgb(h: f32, blue: f32) -> vec3<f32> {
    let x = clamp(h, 0.0, 1.0) * 4.0;
    var c0 = hex(0x7A1B0Cu);
    var c1 = hex(0xD9480Fu);
    var c2 = hex(0xFF7A2Fu);
    var c3 = hex(0xFFC06Au);
    var c4 = hex(0xFFF4DCu);
    if (blue > 0.0) {
        c0 = mix(c0, hex(0x16327Au), blue);
        c1 = mix(c1, hex(0x2C62C8), blue);
        c2 = mix(c2, hex(0x6FB1FFu), blue);
        c3 = mix(c3, hex(0xB6DAFFu), blue);
        c4 = mix(c4, hex(0xF2F8FFu), blue);
    }
    if (x < 1.0) { return mix(c0, c1, x); }
    if (x < 2.0) { return mix(c1, c2, x - 1.0); }
    if (x < 3.0) { return mix(c2, c3, x - 2.0); }
    return mix(c3, c4, x - 3.0);
}

// The one way anything appears or leaves. b is 0 whole, 1 gone; returns (keep, rim): rim is a hot ragged edge.
fn burn(p: vec2<f32>, b: f32, seed: f32) -> vec2<f32> {
    if (b <= 0.0) { return vec2<f32>(1.0, 0.0); }
    let n = fbm(p * 0.085 + vec2<f32>(seed * 7.1, seed * 3.3));
    let d = n - (b * 1.5 - 0.3);
    let keep = smoothstep(-0.004, 0.012, d);
    let rim = (1.0 - smoothstep(0.0, 0.11, d)) * smoothstep(-0.05, 0.0, d) * min(1.0, b * 30.0);
    return vec2<f32>(keep, rim);
}

// What the burn paints on top of a shape: the rim in heat colours, with its own alpha.
fn burn_rim(rim: f32, blue: f32) -> vec4<f32> {
    let c = fire_rgb(0.28 + 0.8 * rim, blue);
    let a = clamp(rim * 1.3, 0.0, 1.0);
    return vec4<f32>(c * a, a);
}
