// Real WebGL2 GPU Optical Horizon Mist + Perspective Halftone renderer.
import { linkPrismProgram, PRISM_HORIZON_FRAG_SRC } from "./prism-shaders";

export interface PrismHorizonRenderer {
  draw(seconds: number, dpr: number): void;
  dispose(): void;
}

export function createPrismHorizonRenderer(canvas: HTMLCanvasElement): PrismHorizonRenderer | null {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    preserveDrawingBuffer: false,
  });
  if (!gl || gl.isContextLost()) return null;

  const prog = linkPrismProgram(gl, PRISM_HORIZON_FRAG_SRC);
  if (!prog) return null;

  gl.useProgram(prog);
  const loc = {
    res: gl.getUniformLocation(prog, "uRes"),
    dpr: gl.getUniformLocation(prog, "uDpr"),
    time: gl.getUniformLocation(prog, "uTime"),
    reach: gl.getUniformLocation(prog, "uReach"),
    intensity: gl.getUniformLocation(prog, "uIntensity"),
    presence: gl.getUniformLocation(prog, "uPresence"),
    prism: gl.getUniformLocation(prog, "uPrism"),
  };

  return {
    draw(seconds: number, dpr: number): void {
      if (gl.isContextLost() || canvas.width < 1 || canvas.height < 1) return;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(prog);
      gl.uniform2f(loc.res, canvas.width, canvas.height);
      gl.uniform1f(loc.dpr, dpr);
      gl.uniform1f(loc.time, seconds);
      gl.uniform1f(loc.reach, 0.36);
      gl.uniform1f(loc.intensity, 0.74 + 0.14 * Math.sin(seconds * 0.42));
      gl.uniform1f(loc.presence, 0.96);
      gl.uniform1f(loc.prism, 0.16);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose(): void {
      gl.deleteProgram(prog);
    },
  };
}
