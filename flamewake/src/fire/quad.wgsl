// The ubershader: one instanced quad per thing, `kind` picks what the fragment paints.
// Local coordinates are logical pixels in the quad's own frame, y down.

struct QOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) id: u32,
};

@vertex
fn vs_quad(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> QOut {
    let i = insts[ii];
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0));
    let lp = corners[vi] * i.v[0].zw;
    let cs = i.v[1].xy;
    let wp = i.v[0].xy + vec2<f32>(lp.x * cs.x - lp.y * cs.y, lp.x * cs.y + lp.y * cs.x);
    var o: QOut;
    o.pos = vec4<f32>(wp.x / g.size.x * 2.0 - 1.0, 1.0 - wp.y / g.size.y * 2.0, 0.0, 1.0);
    o.local = lp;
    o.id = ii;
    return o;
}

fn rot_world(local: vec2<f32>, cs: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(local.x * cs.x - local.y * cs.y, local.x * cs.y + local.y * cs.x);
}

// ---------------------------------------------------------------- the blade

fn blade_at(p: vec2<f32>, a: vec2<f32>, i: Inst, stretch: f32) -> vec4<f32> {
    let L0 = i.v[2].x;
    let W0 = i.v[2].y;
    let bend = i.v[2].z;
    let coal = i.v[2].w;
    let boost = i.v[4].x;
    let flat_ = i.v[4].y;
    let held = i.v[4].z;
    let ph = i.v[4].w;
    let drop = i.v[5].z;
    let alpha = i.v[5].w;

    let L = L0 * (1.0 - 0.14 * flat_);
    let W = W0 * (1.0 + 0.16 * flat_);
    let s = dot(p, a);
    let t = dot(p, vec2<f32>(-a.y, a.x));
    let u = s / L;
    let uc = clamp(u, 0.0, 1.0);

    // the tongue: a width profile around a bent centre line, licking at the tail
    let lick = (gnoise(vec2<f32>(uc * 1.7 - ph * 0.7, ph * 0.31)) - 0.5) * (0.35 - 0.2 * stretch) * uc * uc;
    let c = (bend * uc * uc + lick) * L;
    // a flame tongue: sharp at the tip, belly towards the tail, round end; the tail thins out when it streams
    let tl = clamp(stretch, 0.0, 1.0);
    let belly = pow(uc, 0.85) * sqrt(max(1.0 - uc * uc * uc, 0.0));
    let thin = mix(1.0, 1.6 * pow(1.0 - uc, 0.8), tl);
    let hw = W * 1.67 * belly * thin;
    let dhw = (W * 1.67 * (pow(min(uc + 0.01, 1.0), 0.85) * sqrt(max(1.0 - pow(min(uc + 0.01, 1.0), 3.0), 0.0)) * mix(1.0, 1.6 * pow(1.0 - min(uc + 0.01, 1.0), 0.8), tl) - belly * thin) / 0.01) / L;
    let slope = 2.0 * bend * uc + 0.4 * lick;
    var d = (abs(t - c) - hw) / sqrt(1.0 + dhw * dhw * 0.6 + slope * slope * 0.5);
    d = max(d, -s * 0.8);
    d = max(d, (s - L) * 0.9);

    // tearing at the tail when stretched
    let tear = gnoise(vec2<f32>(s * 0.35 - ph * 2.5, t * 0.5)) - 0.5;
    d += tear * stretch * 2.4 * uc * uc;

    // a round coal and a drop, same field, mixed in
    let r_c = 7.6 + 0.5 * sin(ph * 1.57);
    let d_coal = length(vec2<f32>(s - r_c * 0.9, t)) - r_c;
    let d_drop = length(vec2<f32>(s - 5.5, t)) - 5.6;
    d = mix(d, d_coal, coal);
    d = mix(d, d_drop, drop);

    // heat: a white core running from the tip, gold around it, flame in the body, ember at the tail, coal at the rim
    let cross_ = 1.0 - clamp(abs(t - c) / max(hw, 0.6), 0.0, 1.0);
    let n = gnoise(vec2<f32>(uc * 2.6 - ph * 0.9, t * 0.28 + 3.0));
    let n2 = gnoise(vec2<f32>(uc * 5.0 - ph * 1.7, t * 0.5 + 9.0));
    var h = 1.32 - 1.05 * pow(uc, 0.72);
    h = h * mix(1.0, 0.30 + 0.70 * pow(cross_, 0.55), smoothstep(0.04, 0.45, uc));
    h += 0.55 * (1.0 - smoothstep(0.0, 0.3, uc));
    h += 0.34 * exp(-pow(t - c, 2.0) / max(0.05 * hw * hw + 0.4, 0.1)) * (1.0 - uc) * (0.6 + 0.8 * n2);
    h += (n - 0.5) * 0.5 * (0.3 + uc) * smoothstep(0.0, 0.5, cross_);
    h = max(h, held * (0.95 - 0.25 * uc));
    h += boost * 0.4 * (1.0 - uc);
    let edge = smoothstep(0.0, 1.5 + 0.9 * smoothstep(0.1, 0.5, uc), -d);
    h = mix(0.02, h, pow(edge, 0.7));
    var col = fire_rgb(h, 0.0);
    // the coal glows from within, dull at the rim
    let hc = (0.5 + 0.2 * sin(ph * 1.57)) * smoothstep(0.0, 6.0, -d_coal) + 0.18;
    col = mix(col, fire_rgb(hc + 0.2 * (n - 0.5), 0.0), coal);

    let cf = cov(d);
    let co = cov(d - 1.25 * (1.0 - 0.75 * clamp(stretch, 0.0, 1.0)));
    let outline = vec3<f32>(0.043, 0.027, 0.024);
    let a_out = 0.94 * co;
    let rgb = col * cf + outline * a_out * (1.0 - cf);
    return vec4<f32>(rgb, cf + a_out * (1.0 - cf)) * alpha;
}

fn frag_blade(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let cs = i.v[1].xy;
    let pw = rot_world(local, cs);
    let tip = i.v[3].xy;
    let a = normalize(i.v[3].zw);
    let stretch = i.v[5].x;
    let p = pw - tip;
    let nb = i.v[5].y;
    let sharp = blade_at(p, a, i, stretch);
    if (nb < 0.01) { return sharp; }
    // motion blur: the blade integrated along the path flown during the shutter, jittered so there are no steps
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    let jit = hash21(pw * 1.7 + vec2<f32>(g.time * 31.0, 0.0));
    for (var k = 0; k < 16; k++) {
        let f = (f32(k) + jit) / 16.0;
        let x = f * 7.0;
        let j = min(u32(x), 6u);
        let fr = x - f32(j);
        let q0 = i.v[6u + (j >> 1u)];
        let q1 = i.v[6u + ((j + 1u) >> 1u)];
        var a0 = q0.xy;
        if ((j & 1u) == 1u) { a0 = q0.zw; }
        var a1 = q1.xy;
        if (((j + 1u) & 1u) == 1u) { a1 = q1.zw; }
        let off = mix(a0, a1, fr);
        let w = pow(f, 2.4) + 0.02;
        acc += blade_at(p - off, a, i, stretch) * w;
        wsum += w;
    }
    let trail = acc / wsum * i.v[5].y;
    return over(sharp, trail);
}

// ---------------------------------------------------------------- the hearth

// Density of one flame tongue: p relative to its foot, hgt tall, wid half wide at the belly, leaning by `lean`.
fn tongue(p: vec2<f32>, hgt: f32, wid: f32, lean: f32, t: f32, seed: f32, unrest: f32, nxs: f32) -> f32 {
    let y = p.y / hgt;
    let nx = nxs / wid;
    let rise = t * (1.5 + 1.2 * unrest);
    let b1 = gnoise(vec2<f32>(nx * 1.3 + seed * 9.0, y * 1.5 - rise * 0.6));
    let b2 = gnoise(vec2<f32>(nx * 2.6 + seed * 5.0 + 9.0, y * 3.2 - rise * 1.1));
    var x = p.x / wid - lean * y * y * 1.6;
    x += (b1 - 0.5) * 1.5 * (0.10 + 0.9 * unrest) * smoothstep(0.0, 0.8, y) + (b2 - 0.5) * 0.35 * y;
    // round belly low down, long tapering tongue above
    let belly = 0.3;
    var wp = 0.0;
    if (y < belly) {
        let k = (belly - y) / belly;
        wp = sqrt(max(1.0 - k * k * 0.42, 0.0));
    } else {
        wp = pow(max(1.0 - pow((y - belly) / (1.0 - belly), 1.3), 0.0), 0.78);
    }
    let ridge = gnoise(vec2<f32>(nx * 3.0 + seed * 3.0 + 30.0, y * 2.2 - rise * 1.5));
    let eros = gnoise(vec2<f32>(nx * 4.6 + seed + 50.0, y * 5.5 - rise * 2.6));
    var dens = 1.0 - abs(x) / max(wp, 0.001);
    dens -= (1.0 - ridge * 1.25) * (0.03 + 0.95 * y * y) * (0.55 + unrest * 0.9);
    dens -= (0.5 - eros) * 0.8 * y * (0.5 + unrest);
    dens = min(dens, (1.03 - y) * 3.5);
    return dens;
}

fn eye_almond(p: vec2<f32>, hh: f32, ww: f32, tilt: f32) -> f32 {
    // a leaning almond: pointed at both ends, d < 0 inside; the tilt leans its top away from the middle
    let c = cos(tilt);
    let s = sin(tilt);
    let q = vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
    let k = clamp(abs(q.y) / hh, 0.0, 1.0);
    let w = ww * pow(1.0 - k * k, 0.7);
    return max(abs(q.x) - w, abs(q.y) - hh) * 0.85;
}

fn coal_layer(p: vec2<f32>, bed: f32, bw: f32, layer: i32, t: f32, breath: f32, blue: f32) -> vec4<f32> {
    var d1 = 1000.0;
    var d2 = 1000.0;
    var id1 = 0.0;
    var cy1 = 0.0;
    var n = 5;
    if (layer == 1) { n = 8; }
    for (var k = 0; k < 8; k++) {
        if (k >= n) { break; }
        let fk = f32(k) + 17.0 * f32(layer);
        let r0 = hash21(vec2<f32>(fk, 3.0));
        let r1 = hash21(vec2<f32>(fk, 7.0));
        let r2 = hash21(vec2<f32>(fk, 11.0));
        let r3 = hash21(vec2<f32>(fk, 13.0));
        let cx = ((f32(k) + 0.15 + 0.7 * r0) / f32(n) * 2.0 - 1.0) * bw * 0.94;
        let ends = pow(abs(cx) / bw, 2.0);
        // a bed that thins to single crumbs at both ends; sizes vary threefold
        var sc = (0.35 + 0.65 * r1 * r1 * 1.6) * (1.0 - 0.82 * ends);
        var hgt = bed * 0.64 * sc;
        if (layer == 1) { hgt = bed * 0.4 * sc; }
        let rx = hgt * (1.5 + 1.0 * r2);
        let c = vec2<f32>(cx, hgt * 0.72);
        let a = (r3 - 0.5) * 0.8;
        let ca = cos(a);
        let sa = sin(a);
        let dp = p - c;
        var q = vec2<f32>(dp.x * ca - dp.y * sa, dp.x * sa + dp.y * ca) / vec2<f32>(rx, hgt);
        q += (vec2<f32>(gnoise(p * 0.15 + fk * 5.0), gnoise(p * 0.15 + fk * 5.0 + 40.0)) - 0.5) * 0.45;
        let d = (length(q) - 1.0) * min(rx, hgt) * 0.85;
        if (d < d1) { d2 = d1; d1 = d; id1 = fk; cy1 = hgt; } else if (d < d2) { d2 = d; }
    }
    // the glowing gravel deep between the lumps, only for the back layer
    var dshape = d1;
    var ground = 1000.0;
    if (layer == 0) {
        let e = abs(p.x) / bw;
        let lim = bed * 0.34 * pow(max(1.0 - e * e, 0.0), 0.6);
        ground = max(p.y - lim - (gnoise(vec2<f32>(p.x * 0.2, 4.0)) - 0.5) * 2.0, (abs(p.x) - bw * 0.97) * 0.9);
        dshape = min(d1, ground);
    }
    let wave = 0.5 + 0.5 * sin(t * 0.5 - p.x * 0.03 + id1 * 1.3 + gnoise(vec2<f32>(id1, t * 0.2)) * 3.0);
    let live = (0.55 + 0.45 * wave) * (0.5 + 0.5 * breath);
    var col = vec3<f32>(0.0);
    if (d1 < 0.0) {
        // inside a lump: dark char; cracks, the underside and the seams glow, fading towards the top
        let crk = abs(gnoise(p * 0.24 + id1 * 13.0) - 0.5);
        let up = 1.0 - smoothstep(0.0, bed * 0.75, p.y);
        let crack = (1.0 - smoothstep(0.0, 0.06, crk)) * smoothstep(-6.0, 0.0, d1) * (0.25 + 0.75 * up);
        let under = (1.0 - smoothstep(0.0, cy1 * 0.9, p.y)) * 0.8 * up;
        let seam = (1.0 - smoothstep(0.0, 3.0, d2 - d1)) * 0.75 * (0.3 + 0.7 * up);
        let grain = gnoise(p * 0.5 + id1 * 3.0);
        let glow = clamp(crack * 1.2 + under * 1.1 + seam * 1.1, 0.0, 1.0) * live;
        var base = mix(vec3<f32>(0.07, 0.033, 0.024), vec3<f32>(0.16, 0.07, 0.048), grain);
        if (layer == 0) { base = base * 0.7; }
        col = mix(base, fire_rgb(0.14 + 0.62 * glow, blue), clamp(glow * 1.3, 0.0, 1.0));
        // a faint ember edge along the crown of each lump
        col += fire_rgb(0.3, blue) * 0.22 * (1.0 - smoothstep(0.0, 2.2, -d1)) * live * (0.3 + 0.7 * up);
    } else if (layer == 0 && ground < 0.0) {
        let up = 1.0 - smoothstep(0.0, bed * 0.4, p.y);
        col = fire_rgb(0.18 + 0.5 * live * up + 0.1 * up, blue) * (0.45 + 0.55 * up);
    }
    let cv = cov(dshape);
    let rimo = cov(dshape - 1.1);
    return vec4<f32>(col * cv + vec3<f32>(0.043, 0.027, 0.024) * 0.9 * rimo * (1.0 - cv), cv + 0.9 * rimo * (1.0 - cv));
}

fn frag_hearth(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let hx = i.v[0].z;
    let hy = i.v[0].w;
    let H = i.v[2].x;
    let Wd = i.v[2].y;
    let unrest = i.v[2].z;
    let blue = i.v[3].x;
    let spin = i.v[3].y;
    let white = i.v[3].z;
    let bed = i.v[3].w;
    let eyes_open = i.v[4].x;
    let look = i.v[4].yz;
    let flare = i.v[4].w;
    let breath = i.v[5].x;
    let bw = i.v[5].y;
    let wake = i.v[5].z;
    let alpha = i.v[5].w;
    let t = g.time;
    let p = vec2<f32>(local.x, hy - local.y);   // x from the axis, y up from the bottom edge

    var out = vec4<f32>(0.0);

    // the bed of embers: lumps of char lying down in two layers, lit from deep in the gaps
    if (bed > 0.5) {
        let back = coal_layer(p, bed, bw, 0, t, breath, blue);
        let front = coal_layer(p, bed, bw, 1, t, breath, blue);
        out = over(front, back);
        // a few tiny low flames in the gaps, here and there, never in a row
        for (var k = 0; k < 3; k++) {
            let fk = f32(k);
            let slot = floor(t * 0.35 + fk * 0.7);
            let ph = fract(t * 0.35 + fk * 0.7);
            let fx = (hash21(vec2<f32>(slot, fk + 3.0)) * 2.0 - 1.0) * bw * 0.62;
            let hh = (5.0 + 7.0 * hash21(vec2<f32>(slot, fk))) * sin(ph * PI) * (0.5 + 0.5 * breath);
            if (hh > 1.0) {
                let q = p - vec2<f32>(fx, bed * 0.22);
                let dn = tongue(q, hh, 2.2, 0.5, t, fk + slot, 1.0, q.x);
                let a = smoothstep(0.0, 0.25, dn) * step(0.0, q.y + 1.0) * 0.9;
                let fl = vec4<f32>(fire_rgb(0.3 + 0.3 * (1.0 - q.y / hh), blue) * a, a);
                out = over(fl, out);
            }
        }
    }

    // the flame: a wide round belly, one main tongue that leans, side tongues that part and dissolve
    if (H > 2.0) {
        // turning round its axis: the noise slides sideways on a cylinder, the shape does not move
        var xx = p.x;
        if (abs(spin) > 0.001) {
            let ang = asin(clamp(p.x / (Wd * 1.1), -1.0, 1.0)) + t * spin;
            xx = sin(ang) * Wd * 1.1;
        }
        let lean = (gnoise(vec2<f32>(t * 0.7, 1.7)) - 0.5) * 0.9 + 0.12;
        var dens = tongue(p, H * 1.2, Wd, lean, t, 0.0, unrest + 0.18, xx);
        var hmod = 0.0;
        // side tongues: born low on the flank, rise, thin out and let go
        for (var k = 0; k < 2; k++) {
            let fk = f32(k);
            let ph = fract(t * (0.42 + 0.07 * fk) + fk * 0.5 + hash21(vec2<f32>(floor(t * 0.42 + fk * 0.5), fk)) * 0.0);
            let side = select(-1.0, 1.0, k == 0);
            let sc = side * Wd * (0.5 + 0.5 * ph);
            let hs = H * (0.38 + 0.1 * fk) * (1.0 - 0.55 * ph);
            let base = vec2<f32>(sc, H * (0.1 + 0.42 * ph));
            let ds = tongue(p - base, hs, Wd * 0.3 * (1.0 - 0.5 * ph), side * 0.5, t + fk * 3.0, 1.0 + fk, unrest, xx - base.x);
            let fade = (1.0 - smoothstep(0.55, 1.0, ph)) * smoothstep(0.0, 0.08, ph);
            let dsv = ds * fade - (1.0 - fade) * 0.5;
            if (dsv > dens) { dens = dsv; hmod = -0.25 * ph; }
        }
        // heat is born at the bottom middle, never even: white there, gold, flame, ember towards the edge and the tip
        let org = vec2<f32>(0.0, H * 0.04);
        let rr = length((p - org) / vec2<f32>(Wd * 1.1, H * 1.02));
        var h = 1.28 - 1.0 * pow(rr, 1.05) + hmod;
        h += white * 0.5 * (1.0 - smoothstep(0.0, 1.0, rr)) + 0.55 * flare * (1.0 - rr);
        h += (gnoise(vec2<f32>(p.x * 0.14, p.y * 0.11 - t * 2.0)) - 0.5) * 0.3 * dens;
        // the very edge of the tongue is coal, so it stands on a white page
        let rim = smoothstep(0.0, 0.12, dens);
        h = mix(0.03, h, rim);
        h = clamp(h, 0.0, 1.25);
        let af = smoothstep(0.0, 0.09, dens);
        let fl = vec4<f32>(fire_rgb(h, blue) * af, af);
        out = over(fl, out);
        // the eyes: two dark almonds cut into the brightest part of the body
        if (eyes_open > 0.01 && H > 22.0) {
            let vis = smoothstep(22.0, 34.0, H) * min(eyes_open * 3.0, 1.0);
            let ec = vec2<f32>(0.0, H * 0.31) + look;
            let hh = H * 0.088;
            let ww = H * 0.04 * (0.12 + 0.88 * clamp(eyes_open, 0.0, 1.0));
            let pe = p - ec;
            let de = min(eye_almond(pe - vec2<f32>(-Wd * 0.34, 0.0), hh, ww, 0.13), eye_almond(pe - vec2<f32>(Wd * 0.34, 0.0), hh, ww, -0.13));
            let ca = (1.0 - smoothstep(-0.6, 0.6, de)) * vis * af;
            var ecol = mix(hex(0x2A0E07u), hex(0x0A1830u), blue);
            out = vec4<f32>(mix(out.rgb, ecol * out.a, ca), out.a);
        }
    }
    // when it wakes from the coals, two narrow slits of light
    if (wake > 0.01 && bed > 0.5) {
        let ec = vec2<f32>(0.0, bed * 0.6);
        let pe = p - ec;
        let de = min(eye_almond(pe - vec2<f32>(-9.0, 0.0), 4.2, 0.9, -0.2), eye_almond(pe - vec2<f32>(9.0, 0.0), 4.2, 0.9, 0.2));
        let ce = cov(de) * wake;
        let halo = (1.0 - smoothstep(0.0, 4.0, de)) * 0.35 * wake;
        let le = vec4<f32>(vec3<f32>(1.0, 0.95, 0.82) * ce + fire_rgb(0.85, blue) * halo, clamp(ce + halo, 0.0, 1.0));
        out = over(le, out);
    }
    return out * alpha;
}

// ---------------------------------------------------------------- small things

fn frag_part(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let len = i.v[2].x;
    let rad = i.v[2].y;
    let heat = i.v[2].z;
    let alpha = i.v[2].w;
    let style = i.v[3].x;
    let blue = i.v[3].y;
    // x forward along the velocity, the tail behind
    let x = local.x - i.v[3].w;
    let f = clamp(-x / max(len, 0.001), 0.0, 1.0);
    if (style > 1.5) {
        // smoke: a soft grey-brown puff
        let q = length(local) / rad;
        let n = gnoise(local * 0.18 + vec2<f32>(i.v[3].z, 0.0));
        let a = (1.0 - smoothstep(0.35, 1.0, q + (n - 0.5) * 0.5)) * alpha;
        let c = mix(vec3<f32>(0.22, 0.17, 0.15), vec3<f32>(0.5, 0.42, 0.38), 1.0 - q);
        return vec4<f32>(c * a, a);
    }
    var r = rad * (1.0 - 0.75 * f);
    if (x > 0.0) { r = rad * sqrt(max(1.0 - (x * x) / (rad * rad), 0.0)); }
    let d = abs(local.y) - r;
    let along = select(0.0, 1.0, x < -len);
    let dd = max(d, (-x - len) * 0.5);
    var h = heat * (1.0 - 0.6 * f) + 0.15 * (1.0 - f);
    let core = cov(dd);
    let col = fire_rgb(h, blue);
    let halo = (1.0 - smoothstep(0.0, rad * 2.2, max(dd, 0.0))) * 0.35 * alpha;
    let a = core * alpha * (1.0 - 0.7 * f);
    let rgb = col * a + col * halo * 0.5;
    return vec4<f32>(rgb, clamp(a + halo * 0.5, 0.0, 1.0));
}

fn frag_ring(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let r = i.v[2].x;
    let hw = i.v[2].y;
    let heat = i.v[2].z;
    let alpha = i.v[2].w;
    let d = abs(length(local) - r) - hw;
    let ang = atan2(local.y, local.x);
    let n = gnoise(vec2<f32>(ang * 2.2, r * 0.05 + i.v[3].x));
    let dd = d + (n - 0.5) * 1.6;
    let cf = cov(dd);
    let co = cov(dd - 1.0);
    let col = fire_rgb(heat * (0.8 + 0.4 * n), 0.0);
    let a_o = 0.55 * co * (1.0 - cf);
    return vec4<f32>(col * cf + vec3<f32>(0.043, 0.027, 0.024) * a_o, cf + a_o) * alpha;
}

fn frag_wave(i: Inst, local: vec2<f32>) -> vec4<f32> {
    // a low wave of heat running outwards along the bottom edge; local y runs up from the bottom edge
    let r = i.v[2].x;
    let wd = i.v[2].y;
    let heat = i.v[2].z;
    let alpha = i.v[2].w;
    let hy = i.v[0].w;
    let y = hy - local.y;
    let ax = abs(local.x);
    let bump = exp(-pow((ax - r) / wd, 2.0));
    let n = gnoise(vec2<f32>(local.x * 0.06 - g.time * 2.0, y * 0.25));
    let hgt = (6.0 + 12.0 * bump) * (0.7 + 0.6 * n);
    let d = (y - hgt) * 0.8;
    let c = cov(d) * bump * alpha;
    let h = heat * (0.55 + 0.5 * (1.0 - y / max(hgt, 1.0)));
    let col = fire_rgb(h, i.v[3].x);
    return vec4<f32>(col * c, c);
}


// ---------------------------------------------------------------- chips and letters

fn rrect_sd(p: vec2<f32>, hs: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - hs + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Arclength along the outline of a rounded rectangle, clockwise from the left end of the top edge.
fn perimeter(p: vec2<f32>, hs: vec2<f32>, r: f32) -> f32 {
    let a = hs.x - r;
    let b = hs.y - r;
    let hp = 0.5 * PI * r;
    if (p.y < -b && abs(p.x) <= a) { return p.x + a; }
    if (p.x > a && p.y < -b) { return 2.0 * a + r * (atan2(p.y + b, p.x - a) + 0.5 * PI); }
    if (p.x > a && abs(p.y) <= b) { return 2.0 * a + hp + (p.y + b); }
    if (p.x > a && p.y > b) { return 2.0 * a + hp + 2.0 * b + r * atan2(p.y - b, p.x - a); }
    if (abs(p.x) <= a && p.y > b) { return 2.0 * a + 2.0 * hp + 2.0 * b + (a - p.x); }
    if (p.x < -a && p.y > b) { return 4.0 * a + 2.0 * hp + 2.0 * b + r * (atan2(p.y - b, p.x + a) - 0.5 * PI); }
    if (p.x < -a && abs(p.y) <= b) { return 4.0 * a + 3.0 * hp + 2.0 * b + (b - p.y); }
    return 4.0 * a + 3.0 * hp + 4.0 * b + r * (atan2(p.y + b, p.x + a) + PI);
}

fn frag_chip(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let hs = i.v[2].xy * 0.5;
    let r = i.v[2].z;
    let fuse = i.v[2].w;
    let ldir = i.v[3].xy;
    let lk = i.v[3].z;
    let blue = i.v[3].w;
    let flash = i.v[4].x;
    let fill_a = i.v[4].y;
    let keycap = i.v[4].z;
    let d = rrect_sd(local, hs, r);
    var fill = hex(0x140D0Au);
    if (keycap > 0.5) { fill = hex(0x1F1511u); }
    let cf = cov(d);
    // the near edge is lit by the nearest flame, nothing else lights a chip
    let e = 0.75;
    let gx = rrect_sd(local + vec2<f32>(e, 0.0), hs, r) - rrect_sd(local - vec2<f32>(e, 0.0), hs, r);
    let gy = rrect_sd(local + vec2<f32>(0.0, e), hs, r) - rrect_sd(local - vec2<f32>(0.0, e), hs, r);
    let n = normalize(vec2<f32>(gx, gy) + vec2<f32>(0.0001, 0.0));
    let lit = lk * smoothstep(-0.25, 0.85, dot(n, ldir));
    let hair = cov(abs(d + 0.5) - 0.5) ;
    var hair_col = mix(vec3<f32>(1.0, 0.77, 0.59), fire_rgb(0.66, blue), lit);
    var hair_a = mix(0.10, 0.9, lit);
    var char_a = 0.0;
    var glow = vec3<f32>(0.0);
    var glow_a = 0.0;
    var head = vec4<f32>(0.0);
    if (fuse >= 0.0) {
        let P = 4.0 * (hs.x - r) + 4.0 * (hs.y - r) + TAU * r;
        let s = perimeter(local, hs, r);
        let hd = fuse * P;
        hair_col = mix(hair_col, hex(0xA8978Bu), 0.8 * (1.0 - lit));
        hair_a = max(hair_a, 0.5 * (1.0 - lit));
        if (s < hd) {
            char_a = 1.0;
            let behind = hd - s;
            glow_a = exp(-behind / 22.0) * 0.9;
            glow = fire_rgb(0.5 + 0.45 * exp(-behind / 9.0), 0.0);
        }
        let hp = i.v[5].xy;
        let dh = length(local - hp);
        let core = 1.0 - smoothstep(1.3, 2.6, dh);
        let halo = (1.0 - smoothstep(0.0, 11.0, dh)) * 0.5;
        head = vec4<f32>(vec3<f32>(1.0, 0.96, 0.86) * core + fire_rgb(0.8, 0.0) * halo, clamp(core + halo, 0.0, 1.0)) * step(0.5, fuse + 1.0) * select(1.0, 0.0, fuse >= 1.0);
    }
    var col = fill;
    col = mix(col, hair_col, hair * hair_a);
    col = mix(col, vec3<f32>(0.02, 0.012, 0.01), hair * char_a);
    col = mix(col, glow, hair * glow_a);
    col = mix(col, vec3<f32>(1.0, 0.96, 0.88), flash * 0.55);
    let a = cf * fill_a;
    var c = vec4<f32>(col * a, a);
    c = over(head * cov(d - 6.0), c);
    return c;
}

fn frag_word(i: Inst, local: vec2<f32>) -> vec4<f32> {
    let hs = i.v[0].zw;
    let src = i.v[2];
    let uv = (src.xy + (local + hs) / (2.0 * hs) * src.zw) / 2048.0;
    let s = textureSampleLevel(atlas, samp, uv, 0.0);
    let heat = i.v[3].x;
    let sharp = i.v[3].y;
    let cool = i.v[3].z;
    let reveal = i.v[3].w;
    let tc = i.v[4].xyz;
    let alpha = i.v[4].w;
    var cv = mix(s.r, s.g, sharp);
    var col = mix(fire_rgb(heat, i.v[5].x), tc, cool);
    if (reveal < 1.5) {
        // burnt in from the left: a hot gold edge runs ahead of the letters
        let xl = local.x + hs.x;
        let front = reveal * (2.0 * hs.x + 16.0);
        let vis = 1.0 - smoothstep(front - 10.0, front, xl);
        let hot = smoothstep(front - 16.0, front - 2.0, xl) * (1.0 - smoothstep(front - 2.0, front, xl));
        col = mix(col, fire_rgb(1.0, i.v[5].x), clamp(hot * 1.4, 0.0, 1.0));
        cv = cv * vis;
    }
    let a = cv * alpha;
    return vec4<f32>(col * a, a);
}

@fragment
fn fs_quad(in: QOut) -> @location(0) vec4<f32> {
    let i = insts[in.id];
    let kind = u32(i.v[1].z + 0.5);
    var c = vec4<f32>(0.0);
    switch kind {
        case 0u: { c = frag_blade(i, in.local); }
        case 1u: { c = frag_hearth(i, in.local); }
        case 2u: { c = frag_wave(i, in.local); }
        case 3u: { c = frag_chip(i, in.local); }
        case 4u: { c = frag_word(i, in.local); }
        case 5u: { c = frag_part(i, in.local); }
        case 6u: { c = frag_ring(i, in.local); }
        default: {}
    }
    let b = i.v[1].w;
    if (b > 0.0) {
        let br = burn(i.v[0].xy + rot_world(in.local, i.v[1].xy), b, 0.0);
        let rim = burn_rim(br.y, 0.0) * c.a;
        c = over(rim, c * br.x);
    }
    return c;
}
