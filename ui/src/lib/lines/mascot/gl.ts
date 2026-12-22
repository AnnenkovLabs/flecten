import type { Character } from "./characters";
import main from "./mascot.frag?raw";
import type { Pose } from "./pose";
import shapes from "./shapes.glsl?raw";

const vertex = "#version 300 es\nin vec2 p; void main(){gl_Position=vec4(p,0.,1.);}";
const fragment = `#version 300 es\nprecision highp float;\n${shapes}\n${main}`;
export const SHEET = 512;

export interface MascotView {
  /** Pixels to render, at most SHEET. */
  px: number;
  /** World half-extent shown; the body fills about 1. */
  extent: number;
  /** 0 flat and crisp (small sizes) to 1 with plush fibres. */
  detail: number;
  /** Bigger eyes at small sizes. */
  eyeBoost: number;
}

/**
 * One WebGL2 canvas for every mascot on the page: browsers cap live contexts, so each mascot gets a copy
 * of the shared canvas into its own 2D canvas instead of a context of its own.
 */
export interface MascotRenderer {
  readonly canvas: HTMLCanvasElement;
  render(character: Character, pose: Pose, view: MascotView): void;
  lost(): boolean;
  dispose(): void;
}

export function createMascotRenderer(onLost: () => void): MascotRenderer {
  const canvas = document.createElement("canvas");
  canvas.width = SHEET;
  canvas.height = SHEET;
  const context = canvas.getContext("webgl2", {
    alpha: true,
    antialias: false,
    premultipliedAlpha: true,
    preserveDrawingBuffer: false,
    powerPreference: "low-power",
  });
  if (!context) throw new Error("Mascots need WebGL2");
  const gl: WebGL2RenderingContext = context;
  const program = gl.createProgram();
  const locations = new Map<string, WebGLUniformLocation | null>();
  const compile = (kind: number, source: string): WebGLShader => {
    const shader = gl.createShader(kind);
    if (!shader) throw new Error("Mascots could not allocate a shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS))
      throw new Error(gl.getShaderInfoLog(shader) ?? "Mascot shader failed");
    return shader;
  };
  gl.attachShader(program, compile(gl.VERTEX_SHADER, vertex));
  gl.attachShader(program, compile(gl.FRAGMENT_SHADER, fragment));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS))
    throw new Error(gl.getProgramInfoLog(program) ?? "Mascot program failed");
  gl.useProgram(program);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const position = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(position);
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
  const at = (name: string): WebGLUniformLocation | null => {
    if (!locations.has(name)) locations.set(name, gl.getUniformLocation(program, name));
    return locations.get(name) ?? null;
  };
  const onContextLost = (event: Event): void => {
    event.preventDefault();
    onLost();
  };
  canvas.addEventListener("webglcontextlost", onContextLost);

  return {
    canvas,
    lost: () => gl.isContextLost(),
    render(character, pose, view) {
      if (gl.isContextLost()) return;
      const px = Math.max(8, Math.min(SHEET, Math.round(view.px)));
      gl.viewport(0, 0, px, px);
      gl.uniform2f(at("uRes"), px, px);
      gl.uniform1f(at("uExtent"), view.extent);
      gl.uniform1i(at("uShape"), character.outline);
      gl.uniform3f(at("uRot"), pose.yaw, pose.pitch, pose.roll);
      gl.uniform2f(at("uPos"), pose.x, pose.y);
      gl.uniform2f(at("uSquash"), pose.squash, 1 / Math.sqrt(pose.squash));
      gl.uniform3fv(at("uBase"), character.base);
      gl.uniform3fv(at("uShade"), character.shade);
      gl.uniform3fv(at("uLight"), character.light);
      gl.uniform4fv(at("uBody"), character.body);
      gl.uniform4f(
        at("uFace"),
        character.face[0],
        character.face[1],
        character.face[2],
        character.face[3] * pose.eyes,
      );
      gl.uniform4f(at("uEyes"), pose.lookX, pose.lookY, pose.lid, pose.sleep);
      gl.uniform2f(at("uStyle"), view.detail, view.eyeBoost);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    },
    dispose() {
      canvas.removeEventListener("webglcontextlost", onContextLost);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}

/** Copies the finished frame (drawn at the canvas's bottom left) into a 2D canvas. Must run in the same task as render. */
export function copyFrame(from: MascotRenderer, to: CanvasRenderingContext2D, px: number): void {
  const { width, height } = to.canvas;
  to.clearRect(0, 0, width, height);
  to.imageSmoothingEnabled = true;
  to.imageSmoothingQuality = "high";
  const size = Math.max(8, Math.min(SHEET, Math.round(px)));
  to.drawImage(from.canvas, 0, SHEET - size, size, size, 0, 0, width, height);
}
