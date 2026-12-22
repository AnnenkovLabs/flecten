// The creature of the first evening: the flame from the logo. Before "Разжечь" it is a dark coal with two closed slits;
// after it, the same body flares up, the eyes open and blink. The body is the logo's shape, filled by a fire shader.
import { forwardRef, useEffect, useRef } from "react";
import { useWords } from "./words";

const BODY = "M92 22C100 62 150 78 178 112C190 92 188 76 180 60C212 88 222 124 218 158C212 204 176 234 130 234C80 234 44 202 42 156C41 128 54 108 68 92C72 108 80 116 90 118C104 92 106 54 92 22Z";
const VIEW = "38 16 188 222";
const MASK = `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns='http://www.w3.org/2000/svg' viewBox='${VIEW}'><path d='${BODY}' fill='black'/></svg>`)}")`;

const VERT = `#version 300 es
in vec2 a; out vec2 uv; void main(){ uv = a * .5 + .5; gl_Position = vec4(a, 0., 1.); }`;
const FRAG = `#version 300 es
precision highp float;
in vec2 uv; out vec4 o;
uniform float uTime, uHeat, uFlare;
float h21(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float vn(vec2 p){ vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(h21(i), h21(i + vec2(1, 0)), f.x), mix(h21(i + vec2(0, 1)), h21(i + vec2(1, 1)), f.x), f.y); }
float fbm(vec2 p){ float a = .5, s = 0.; for (int i = 0; i < 4; i++){ s += a * vn(p); p = p * 2.03 + 11.7; a *= .5; } return s; }
vec3 ramp(float h){
  vec3 c = mix(vec3(.239, .053, .024), vec3(.478, .106, .047), smoothstep(.0, .2, h));
  c = mix(c, vec3(.851, .282, .059), smoothstep(.2, .42, h));
  c = mix(c, vec3(1., .478, .184), smoothstep(.42, .62, h));
  c = mix(c, vec3(1., .753, .416), smoothstep(.62, .82, h));
  return mix(c, vec3(1., .957, .863), smoothstep(.84, 1.02, h));
}
void main(){
  vec2 P = vec2(38. + uv.x * 188., 238. - uv.y * 222.);
  float t = uTime;
  float g = 1. - length((P - vec2(130., 200.)) * vec2(1., .9)) / 185.;
  float up = clamp((236. - P.y) / 220., 0., 1.);
  vec2 w = vec2(fbm(P * .02 + vec2(0., -t * .35)), fbm(P * .02 + vec2(7., -t * .5)));
  float f = fbm(vec2(P.x * .026, P.y * .026 - t * .95) + (w - .5) * 1.4);
  float f2 = fbm(vec2(P.x * .055 + 3., P.y * .055 - t * 1.7));
  float heat = g * 1.2 + (f - .5) * .7 + (f2 - .5) * .22 - up * .12;
  vec3 lit = ramp(clamp(heat, 0., 1.05));
  // coal: dark body, ember veins that breathe every four seconds
  float pulse = .5 + .5 * sin(t * 1.5708);
  float vein = 1. - abs(fbm(P * .03 + vec2(2., t * .03)) * 2. - 1.);
  vein = smoothstep(.72, .96, vein);
  vec3 coal = mix(vec3(.15, .062, .04), ramp(.2 + .22 * pulse), vein * (.3 + .55 * g) * (.35 + .65 * pulse));
  coal += vec3(.35, .08, .02) * smoothstep(.2, 1., g) * .22 * pulse;
  float m = smoothstep(0., .35, uHeat * 1.6 - (1. - g) * .9);
  vec3 col = mix(coal, lit, m);
  col += vec3(.5, .36, .2) * uFlare * smoothstep(-.2, .9, g);
  o = vec4(col, 1.);
}`;

export const Creature = forwardRef<HTMLDivElement, { lit: boolean; still: boolean; look?: boolean }>(function Creature({ lit, still, look }, ref) {
  const w0 = useWords();
  const canvas = useRef<HTMLCanvasElement>(null);
  const eyes = useRef<SVGGElement>(null);
  const want = useRef({ lit, still, at: 0 });
  const kick = useRef<() => void>(() => {});
  useEffect(() => {
    if (lit && !want.current.lit) want.current.at = performance.now();
    want.current.lit = lit;
    want.current.still = still;
    kick.current();
  }, [lit, still]);

  useEffect(() => {
    const el = canvas.current;
    const gl = el?.getContext("webgl2", { antialias: false, alpha: false, preserveDrawingBuffer: true, powerPreference: "low-power" });
    if (!el || !gl) return;
    const sh = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); return s; };
    const prog = gl.createProgram()!;
    gl.attachShader(prog, sh(gl.VERTEX_SHADER, VERT));
    gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, FRAG));
    gl.linkProgram(prog);
    gl.useProgram(prog);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, "a");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const uT = gl.getUniformLocation(prog, "uTime"), uH = gl.getUniformLocation(prog, "uHeat"), uF = gl.getUniformLocation(prog, "uFlare");
    const W = 188 * 1.5, H = 222 * 1.5;
    el.width = W; el.height = H; gl.viewport(0, 0, W, H);
    let raf = 0, last = performance.now(), time = 3, heat = 0;
    const frame = (now: number) => {
      raf = 0;
      const w = want.current;
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      const target = w.lit ? 1 : 0;
      heat = w.still ? target : heat + (target - heat) * (1 - Math.exp(-dt * 2.6));
      if (!w.still) time += dt;
      const flare = w.lit && !w.still ? Math.max(0, 1 - (now - w.at) / 1100) ** 2 : 0;
      gl.uniform1f(uT, time); gl.uniform1f(uH, heat); gl.uniform1f(uF, flare);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      el.parentElement?.style.setProperty("--glow", String(0.12 + heat * 0.5 + flare * 0.3));
      if (!document.hidden && (!w.still || Math.abs(target - heat) > 0.001)) raf = requestAnimationFrame(frame);
    };
    kick.current = () => { if (!raf) { last = performance.now(); raf = requestAnimationFrame(frame); } };
    kick.current();
    const vis = () => kick.current();
    document.addEventListener("visibilitychange", vis);
    return () => { cancelAnimationFrame(raf); document.removeEventListener("visibilitychange", vis); };
  }, []);

  // the eyes follow the pointer by at most 2 px
  useEffect(() => {
    const move = (e: PointerEvent) => {
      const g = eyes.current, r = g?.ownerSVGElement?.getBoundingClientRect();
      if (!g || !r) return;
      const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height * 0.7), d = Math.hypot(dx, dy) || 1, k = Math.min(1, d / 220);
      g.style.setProperty("--ex", String((dx / d) * k));
      g.style.setProperty("--ey", String((dy / d) * k * 0.7));
    };
    window.addEventListener("pointermove", move, { passive: true });
    return () => window.removeEventListener("pointermove", move);
  }, []);

  return (
    <div className="creature" ref={ref} data-lit={lit} data-look={look ? "true" : undefined} role="img" aria-label={w0.spark}>
      <div className="creature-body" style={{ WebkitMaskImage: MASK, maskImage: MASK }}>
        <canvas ref={canvas} />
      </div>
      <svg className="creature-eyes" viewBox={VIEW} aria-hidden="true">
        <g ref={eyes} className="eyes">
          <path className="eye" d="M96 150C104 158 106 174 100 188C91 180 89 162 96 150Z" />
          <path className="eye" d="M162 150C169 162 167 180 158 188C152 174 154 158 162 150Z" />
        </g>
      </svg>
    </div>
  );
});
