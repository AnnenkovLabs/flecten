export type Rgb = [number, number, number];
/** Deep, body and crest of one light, channels from 0 to 1. */
export type Tones = [Rgb, Rgb, Rgb];

const VERTEX = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";

/** One cloth of light in two cuts: the wide folds of the sidebar and the single fold of a button. */
const FRAGMENT = `precision highp float;
uniform vec2 r;uniform float m,t,d,k;uniform vec3 a,b,c;
float h(vec2 p){return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453);}
void main(){
  vec2 q=vec2(gl_FragCoord.x,r.y-gl_FragCoord.y)/k;vec2 p=q/150.;
  if(m>.5){
    vec2 u=q*k/r.x;float s=u.x*.86-u.y*.52+.05*sin(u.y*4.2+t*.55)+.03*sin(t*.37);
    vec3 col=mix(mix(a,b,.62),b*1.22+.03,smoothstep(-.45,.75,s));
    float e=s-.33,g=s+.1;
    col=mix(col,c,.8*exp(-pow(e/.075,2.))*smoothstep(1.1,.1,u.y));
    col*=1.-.42*smoothstep(0.,.05,e)*exp(-max(e,0.)/.2);
    col=mix(col,c,.24*exp(-pow(g/.06,2.)));
    col*=1.-.3*smoothstep(0.,.05,g)*exp(-max(g,0.)/.14);
    gl_FragColor=vec4(clamp(col+(h(gl_FragCoord.xy)-.5)/120.,0.,1.),1.);return;
  }
  float w=p.x*2.1+.55*sin(p.y*2.3+t*.21)+.28*sin(p.x*3.1-p.y*1.7-t*.16);
  float s=sin(w*3.1+p.y*1.5);float big=.5+.5*s;
  float pl=.5+.5*sin(w*15.+p.y*3.+2.2*s);
  float lit=pow(big,1.6)*(.62+.38*pl);
  float crest=pow(big,7.)*pow(pl,2.2);
  float side=mix(.45,1.15,smoothstep(0.,r.x/k,q.x));
  vec3 col=mix(a,b,lit*side);col=mix(col,c,crest*side*.6);col*=.55+.6*side;
  float f=1.-smoothstep(d*.18,d,q.y+9.*sin(p.x*3.+t*.2));f=f*f*(3.-2.*f);
  col+=(h(gl_FragCoord.xy)-.5)/90.;
  gl_FragColor=vec4(clamp(col,0.,1.)*f,f);
}`;

export interface LightPaint {
  /** The picture; every paint starts at its bottom left corner. */
  canvas: HTMLCanvasElement;
  resize(width: number, height: number): void;
  cloth(width: number, height: number, tones: Tones, time: number, depth: number, k: number): void;
  button(size: number, tones: Tones, time: number): void;
}

/** Null where WebGL is missing: the light then falls back to a plain gradient. */
export function createLightPaint(): LightPaint | null {
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl", { premultipliedAlpha: true, alpha: true });
  const program = gl?.createProgram();
  if (!gl || !program) return null;
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const point = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(point);
  gl.vertexAttribPointer(point, 2, gl.FLOAT, false, 0, 0);
  const at = (name: string): WebGLUniformLocation | null => gl.getUniformLocation(program, name);
  const [r, m, t, d, k, a, b, c] = [..."rmtdkabc"].map(at);

  function paint(width: number, height: number, tones: Tones, time: number, cut: number): void {
    if (!gl) return;
    gl.viewport(0, 0, width, height);
    gl.uniform2f(r ?? null, width, height);
    gl.uniform1f(m ?? null, cut);
    gl.uniform1f(t ?? null, time);
    gl.uniform3fv(a ?? null, tones[0]);
    gl.uniform3fv(b ?? null, tones[1]);
    gl.uniform3fv(c ?? null, tones[2]);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  return {
    canvas,
    resize(width, height) {
      if (canvas.width < width) canvas.width = width;
      if (canvas.height < height) canvas.height = height;
    },
    cloth(width, height, tones, time, depth, scale) {
      gl.uniform1f(d ?? null, depth);
      gl.uniform1f(k ?? null, scale);
      paint(width, height, tones, time, 0);
    },
    button(size, tones, time) {
      gl.uniform1f(k ?? null, 1);
      paint(size, size, tones, time, 1);
    },
  };
}
