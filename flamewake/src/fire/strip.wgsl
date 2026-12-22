// Flame ribbons and burning lines: triangles with a distance from the centre line and an age.

struct SIn {
    @location(0) pos: vec2<f32>,
    @location(1) side: f32,
    @location(2) along: f32,
    @location(3) age: f32,
    @location(4) hw: f32,
    @location(5) seed: f32,
    @location(6) burn: f32,
    @location(7) style: f32,
    @location(8) heat: f32,
};

struct SOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) side: f32,
    @location(1) along: f32,
    @location(2) age: f32,
    @location(3) hw: f32,
    @location(4) seed: f32,
    @location(5) burn: f32,
    @location(6) style: f32,
    @location(7) heat: f32,
    @location(8) wp: vec2<f32>,
};

@vertex
fn vs_strip(v: SIn) -> SOut {
    var o: SOut;
    o.pos = vec4<f32>(v.pos.x / g.size.x * 2.0 - 1.0, 1.0 - v.pos.y / g.size.y * 2.0, 0.0, 1.0);
    o.side = v.side; o.along = v.along; o.age = v.age; o.hw = v.hw; o.seed = v.seed;
    o.burn = v.burn; o.style = v.style; o.heat = v.heat; o.wp = v.pos;
    return o;
}

@fragment
fn fs_strip(v: SOut) -> @location(0) vec4<f32> {
    let hw = max(v.hw, 0.05);
    let s = abs(v.side);
    var d = s - hw;
    var h = v.heat;
    var alpha = 1.0;
    var outline = 1.0;
    if (v.style < 0.5) {
        // the ribbon behind the spark: k runs 0 at the spark to 1 at the tail; it thins, its edges lick, it tears into tongues and embers
        let k = clamp(v.heat, 0.0, 1.0);
        let streak = gnoise(vec2<f32>(v.along * 0.022 - g.time * 1.6 + v.seed * 9.0, v.side * 0.34));
        let lick = gnoise(vec2<f32>(v.along * 0.06 - g.time * 3.0, v.side * 0.5 + 3.0));
        let wob = (gnoise(vec2<f32>(v.along * 0.035 - g.time * 2.2, v.seed * 3.0)) - 0.5) * 4.0 * k * k;
        d = abs(v.side - wob) - hw + (lick - 0.5) * 3.0 * k * (0.3 + k);
        let cross_ = 1.0 - clamp(abs(v.side - wob) / hw, 0.0, 1.0);
        // white only in the first 15 percent, then gold, flame, ember
        var hh = 1.12 - 0.38 * smoothstep(0.0, 0.18, k);
        hh = hh - 0.28 * smoothstep(0.15, 0.5, k) - 0.38 * smoothstep(0.45, 0.95, k);
        h = hh * (0.62 + 0.38 * cross_) + (streak - 0.5) * 0.3;
        alpha = 1.0 - smoothstep(0.55, 1.0, k + (streak - 0.5) * 0.7);
        outline = 0.75 * (1.0 - smoothstep(0.16, 0.34, k));
    } else {
        // a line drawn by a burning point: white at once, cooling to flame, then standing still
        let k = clamp(v.age / 0.9, 0.0, 1.0);
        let n = gnoise(vec2<f32>(v.along * 0.09 - g.time * 0.6, v.seed * 13.0));
        let cross_ = 1.0 - clamp(s / hw, 0.0, 1.0);
        h = mix(1.1, 0.52, smoothstep(0.0, 1.0, pow(k, 0.6))) * (0.78 + 0.22 * cross_) + (n - 0.5) * 0.12;
        d += (n - 0.5) * 0.6;
    }
    let br = burn(v.wp, v.burn, v.seed);
    let col = fire_rgb(h, 0.0);
    let cf = cov(d) * alpha;
    let co = cov(d - 1.25) * outline;
    let a_o = 0.92 * co * (1.0 - cf);
    var c = vec4<f32>(col * cf + vec3<f32>(0.043, 0.027, 0.024) * a_o, cf + a_o);
    return over(burn_rim(br.y, 0.0) * c.a, c * br.x);
}
