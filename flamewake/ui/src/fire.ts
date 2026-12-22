// The fire along the bottom of the window: one WebGL2 fragment shader on one canvas.
// Domain-warped noise, a height per column, heat to colour with the stops of docs/DESIGN.md, embers, and a lean towards the pointer.
import { live, onLevel, state, subscribeStore, type FireState } from "./core";

const VERT = `#version 300 es
in vec2 a; void main(){ gl_Position = vec4(a, 0., 1.); }`;

const FRAG = `#version 300 es
precision highp float;
uniform vec2 uRes; uniform float uScale, uTime, uH, uVoice, uThink, uBlue, uCoal, uBreath, uPressX, uPressAge, uEmber, uDark, uPtrX, uPtrK, uStill, uKeepL, uKeepR;
out vec4 o;

float h11(float n){ return fract(sin(n * 127.1) * 43758.5453); }
float h21(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float vn(vec2 p){
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(h21(i), h21(i + vec2(1, 0)), f.x), mix(h21(i + vec2(0, 1)), h21(i + vec2(1, 1)), f.x), f.y);
}
float fbm(vec2 p){ float a = .5, s = 0.; for (int i = 0; i < 4; i++){ s += a * vn(p); p = p * 2.03 + 11.7; a *= .5; } return s; }

vec3 ramp(float h, float blue){
  // coal, ember, flame, gold, white of docs/DESIGN.md; gas blue only for "needs you".
  vec3 c0 = mix(vec3(.478, .106, .047), vec3(.07, .19, .40), blue);
  vec3 c1 = mix(vec3(.851, .282, .059), vec3(.14, .36, .70), blue);
  vec3 c2 = mix(vec3(1., .478, .184), vec3(.30, .62, .95), blue);
  vec3 c3 = mix(vec3(1., .753, .416), vec3(.435, .694, 1.), blue);
  vec3 c4 = mix(vec3(1., .957, .863), vec3(.86, .93, 1.), blue);
  vec3 c = mix(c0 * .45, c0, smoothstep(.04, .2, h));
  c = mix(c, c1, smoothstep(.2, .42, h));
  c = mix(c, c2, smoothstep(.42, .62, h));
  c = mix(c, c3, smoothstep(.62, .82, h));
  return mix(c, c4, smoothstep(.84, 1.02, h));
}

void main(){
  float W = uRes.x / uScale;
  vec2 p = gl_FragCoord.xy / uScale;
  float t = uTime;
  float xs = p.x / W;

  // How high this column burns: a slow swell, separate tongues with dark gaps between them, lower at the walls.
  float swell = vn(vec2(p.x * .009 + t * .2, 3.1));
  float tg = vn(vec2(p.x * (.019 + uThink * .01) + 7. * swell, t * .7 + 7.));
  float tongue = pow(tg, 1.35);
  float prof = (.4 + .8 * swell) * (.38 + 1.0 * tongue) * mix(.5, 1., smoothstep(0., .16, xs) * smoothstep(1., .84, xs)) * (1. - .2 * pow(abs(xs - .5) * 2., 2.));
  // under the controls the fire stays low so that nothing there is read over flames
  float keep = smoothstep(uKeepL - 40., uKeepL + 10., p.x) * (1. - smoothstep(uKeepR - 10., uKeepR + 40., p.x));

  // The pointer: flames lean towards it and stand a little taller near it.
  float dx = uPtrX * W - p.x;
  float near = exp(-dx * dx / (2. * 150. * 150.)) * uPtrK;

  // The place where the user pressed: one low wave of heat runs outwards along the edge.
  float ring = abs(p.x - uPressX * W) - uPressAge * 820.;
  float wave = exp(-ring * ring / (2. * 60. * 60.)) * exp(-uPressAge * 1.9) * step(0., uPressAge) * step(uPressAge, 3.);

  float H = uH * prof * (1. + near * .55 + uVoice * (.7 + .9 * swell)) + wave * 62.;
  H *= mix(1., .7, keep);
  H *= 1. + uBreath * .28 * sin(t * 1.5708 * (1. - uStill));
  H = max(H, 2.);

  float lean = clamp(dx, -240., 240.) / 240. * 42. * uPtrK * smoothstep(0., 1., p.y / (H + 24.));
  vec2 q = vec2(p.x + lean, p.y);
  float sp = 1. + uThink * .35;
  vec2 w = vec2(fbm(vec2(q.x * .017, q.y * .021 - t * 1.05 * sp)), fbm(vec2(q.x * .017 + 5.2, q.y * .021 - t * 1.3 * sp + 1.7)));
  q += (w - .5) * vec2(54., 34.) * (.35 + q.y / (H + 12.));
  // thinking: the flame spins about its axis
  q.x += uThink * sin(q.y * .045 - t * 3.2) * 9.;
  float yn = q.y / H;
  float n = fbm(vec2(q.x * .02, q.y * .028 - t * 1.55 * sp));
  float heat = pow(max(1. - yn, 0.), 1.2) * .92 + (n - .5) * .95 * (1. - smoothstep(.8, 1.25, yn)) - .06;
  heat += exp(-p.y / 5.) * .4;              // white only at the roots
  heat += uThink * .2 + wave * .25 + uVoice * .12;
  heat -= uCoal * (.12 + .06 * sin(t * 1.5708 * (1. - uStill)));
  heat *= 1. - uDark * .62;
  heat = clamp(heat, 0., 1.05);

  float top = uRes.y / uScale;
  float a = smoothstep(.05, .21, heat) * smoothstep(top, top - 110., p.y);
  vec3 col = ramp(heat, uBlue) * a;
  float alpha = a;

  // Embers: rise now and then, cool as they go.
  vec3 em = vec3(0.);
  float ea = 0.;
  for (int i = 0; i < 12; i++){
    float s = float(i) * 7.31 + 1.7;
    float per = 5. + h11(s) * 4.5;
    float cyc = floor((t * (1. - uStill) + h11(s + 1.) * per) / per);
    float ph = fract((t * (1. - uStill) + h11(s + 1.) * per) / per);
    float on = step(h11(s + cyc * 1.3), uEmber);
    float ex = h11(s + cyc * 3.7) * W;
    float ey = 8. + ph * (130. + h11(s + 4. + cyc) * 130.) * (.7 + uH / 120.);
    ex += sin(ph * 8. + s) * (10. + 14. * ph) + dx * .0 + (uPtrX * W - ex) * .07 * ph * uPtrK;
    vec2 d = p - vec2(ex, ey);
    float r = 2.4 * (1. - ph * .55);
    float g = exp(-dot(d, d) / (r * r)) * (1. - ph) * on * (.65 + .35 * sin(t * 17. + s));
    em += mix(ramp(.8, uBlue), ramp(.3, uBlue), ph) * g;
    ea = max(ea, g);
  }
  col = col + em * (1. - alpha * .5);
  alpha = max(alpha, ea);
  o = vec4(col, alpha);
}`;

interface Target { h: number; think: number; coal: number; breath: number; ember: number; blue: number; speed: number; dark: number }
const targets: Record<FireState | "dark", Target> = {
  off: { h: 150, think: 0, coal: 0, breath: 0, ember: 0.3, blue: 0, speed: 0.75, dark: 0 },
  listening: { h: 160, think: 0, coal: 0, breath: 0, ember: 0.55, blue: 0, speed: 1.35, dark: 0 },
  thinking: { h: 175, think: 1, coal: 0, breath: 0, ember: 0.6, blue: 0, speed: 1.7, dark: 0 },
  working: { h: 80, think: 0, coal: 1, breath: 0, ember: 0.7, blue: 0, speed: 0.6, dark: 0 },
  waiting: { h: 70, think: 0, coal: 1, breath: 1, ember: 0.12, blue: 0, speed: 0.5, dark: 0 },
  needs: { h: 150, think: 0, coal: 0, breath: 0, ember: 0.4, blue: 1, speed: 1, dark: 0 },
  dark: { h: 9, think: 0, coal: 1, breath: 0.4, ember: 0.05, blue: 0, speed: 0.4, dark: 1 },
};

export const fireHeight = 330;

// WebKitGTK stalls the page when the first picture for the lens of a wave is taken after the fire context exists,
// so the fire is not created until that picture is taken (or four seconds have passed).
let open!: () => void;
const gate = new Promise<void>((r) => { open = r; });
export const fireMayStart = () => Promise.race([gate, new Promise<void>((r) => window.setTimeout(r, 4000))]);
export const openFireGate = () => open();

export function startFire(canvas: HTMLCanvasElement, dark: () => boolean, calm: () => boolean) {
  const gl = canvas.getContext("webgl2", { premultipliedAlpha: true, alpha: true, antialias: false, powerPreference: "low-power" });
  if (!gl) return () => {};
  const sh = (type: number, src: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.error(gl.getShaderInfoLog(s));
    return s;
  };
  const prog = gl.createProgram()!;
  gl.attachShader(prog, sh(gl.VERTEX_SHADER, VERT));
  gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, FRAG));
  gl.linkProgram(prog);
  gl.useProgram(prog);
  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const loc = gl.getAttribLocation(prog, "a");
  gl.enableVertexAttribArray(loc);
  gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
  const U: Record<string, WebGLUniformLocation | null> = {};
  for (const n of ["uKeepL", "uKeepR", "uRes", "uScale", "uTime", "uH", "uVoice", "uThink", "uBlue", "uCoal", "uBreath", "uPressX", "uPressAge", "uEmber", "uDark", "uPtrX", "uPtrK", "uStill"]) U[n] = gl.getUniformLocation(prog, n);

  const RES = 0.55;
  const cur = { ...targets.off, voice: 0, time: 12.3, ptrX: 0.5, ptrK: 0 };
  const ptr = { x: 0.5, k: 0, movedAt: -1e9 };
  const keep = { l: -1e4, r: -1e4 };
  const measure = () => {
    const f = document.querySelector(".dock .field"), st = document.querySelector(".dock .status");
    keep.l = f ? f.getBoundingClientRect().left : -1e4;
    // On a phone the field is the whole width of the dock and there is no status chip beside it.
    keep.r = document.documentElement.dataset.phone === "1" && f ? f.getBoundingClientRect().right : st ? st.getBoundingClientRect().right : -1e4;
  };
  let raf = 0, last = 0, lastDraw = 0, hidden = document.hidden, running = true, heatVar = -1;

  const resize = () => {
    const w = Math.max(1, Math.round(canvas.clientWidth * RES)), h = Math.max(1, Math.round(canvas.clientHeight * RES));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h); }
  };
  const onMove = (e: PointerEvent) => {
    const r = canvas.getBoundingClientRect();
    ptr.x = (e.clientX - r.left) / r.width;
    const fromBottom = window.innerHeight - e.clientY;
    ptr.k = Math.max(0.2, 1 - Math.max(0, fromBottom - 120) / 520);
    ptr.movedAt = performance.now();
    wake();
  };
  const onLeave = () => (ptr.k = 0);

  const draw = (now: number) => {
    const still = calm();
    const st: FireState | "dark" = dark() ? "dark" : state.view === "e3" && state.study.phase === "working" ? "working" : state.fire;
    const tg = { ...targets[st], h: targets[st].h * (state.view === "memory" || state.view === "settings" ? 0.22 : state.view === "e3" && state.study.phase === "working" ? 0.55 : state.view.startsWith("e") && state.view !== "e1" ? 0.5 : 1) };
    const dt = Math.min(0.1, (now - last) / 1000 || 0.016);
    last = now;
    // critically damped approach; in calm mode the picture only changes with the state
    const k = still ? 1 : 1 - Math.exp(-dt * 5.5);
    let moving = false;
    for (const key of ["h", "think", "coal", "breath", "ember", "blue", "speed", "dark"] as const) {
      const d = tg[key] - cur[key];
      if (Math.abs(d) > 0.002) moving = true;
      cur[key] += d * k;
    }
    const lv = still ? 0 : Math.max(0, Math.min(1, live.level)) * (state.fire === "listening" ? 1 : 0);
    const vk = lv > cur.voice ? 1 - Math.exp(-dt * 22) : 1 - Math.exp(-dt * 6);
    cur.voice += (lv - cur.voice) * vk;
    if (Math.abs(lv - cur.voice) > 0.003) moving = true;
    cur.ptrX += (ptr.x - cur.ptrX) * (still ? 1 : 1 - Math.exp(-dt * 9));
    const pk = still ? 0 : ptr.k;
    cur.ptrK += (pk - cur.ptrK) * (1 - Math.exp(-dt * 4));
    if (!still) cur.time += dt * cur.speed;
    resize();
    measure();
    const age = still ? 99 : (now - live.pressAt) / 1000;
    gl.uniform2f(U.uRes!, canvas.width, canvas.height);
    gl.uniform1f(U.uScale!, RES);
    gl.uniform1f(U.uTime!, still ? 8.4 : cur.time);
    gl.uniform1f(U.uH!, cur.h);
    gl.uniform1f(U.uVoice!, cur.voice);
    gl.uniform1f(U.uThink!, cur.think);
    gl.uniform1f(U.uBlue!, cur.blue);
    gl.uniform1f(U.uCoal!, cur.coal);
    gl.uniform1f(U.uBreath!, cur.breath);
    gl.uniform1f(U.uPressX!, live.pressX);
    gl.uniform1f(U.uPressAge!, age);
    gl.uniform1f(U.uEmber!, still ? 0 : cur.ember);
    gl.uniform1f(U.uDark!, cur.dark);
    gl.uniform1f(U.uPtrX!, cur.ptrX);
    gl.uniform1f(U.uPtrK!, cur.ptrK);
    gl.uniform1f(U.uStill!, still ? 1 : 0);
    gl.uniform1f(U.uKeepL!, keep.l);
    gl.uniform1f(U.uKeepR!, keep.r);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    // the lit edge of every surface follows the real heat of the fire
    const heat = Math.round(Math.min(1, (cur.h - 8) / 120 + cur.voice * 0.5) * 20) / 20;
    if (heat !== heatVar) { heatVar = heat; document.documentElement.style.setProperty("--heat", String(heat)); document.documentElement.style.setProperty("--blue", String(Math.round(cur.blue * 20) / 20)); }
    return moving || (!still && (age < 3 || now - ptr.movedAt < 1500 || lv > 0.01 || state.fire !== "off" || cur.voice > 0.01 || cur.ptrK > 0.02));
  };

  const frame = (now: number) => {
    raf = 0;
    if (!running || hidden) return;
    const still = calm();
    const active = !still && (state.fire !== "off" || live.level > 0.01 || now - ptr.movedAt < 1500 || now - live.pressAt < 3000 || dark());
    const interval = still ? 1000 : active ? 1000 / 60 - 1.5 : 1000 / 20 - 2;
    if (now - lastDraw >= interval || still) {
      lastDraw = now;
      const more = draw(now);
      if (still && !more) return; // calm: one picture per change, then nothing
    }
    raf = requestAnimationFrame(frame);
  };
  const wake = () => {
    if (!raf && running && !hidden) { last = performance.now(); raf = requestAnimationFrame(frame); }
  };
  const onVis = () => { hidden = document.hidden; if (hidden) { cancelAnimationFrame(raf); raf = 0; } else wake(); };
  const unsub = subscribeStore(wake);
  const unLevel = onLevel(wake);
  window.addEventListener("pointermove", onMove, { passive: true });
  document.addEventListener("pointerleave", onLeave);
  window.addEventListener("resize", wake);
  document.addEventListener("visibilitychange", onVis);
  canvas.addEventListener("webglcontextlost", (e) => e.preventDefault());
  wake();
  return () => {
    running = false;
    cancelAnimationFrame(raf);
    unsub();
    unLevel();
    window.removeEventListener("pointermove", onMove);
    document.removeEventListener("pointerleave", onLeave);
    window.removeEventListener("resize", wake);
    document.removeEventListener("visibilitychange", onVis);
  };
}
