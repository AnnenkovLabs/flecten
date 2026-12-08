// Real WebGL2 GPU Glyph Field + 2D Wave Equation PDE renderer.
import { linkPrismProgram, PRISM_FIELD_FRAG_SRC } from "./prism-shaders";

const GLYPHS = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const CELL_W = 7;
const CELL_H = 15;
const FONT_SIZE = 10;
const TAU = Math.PI * 2;
const WAVE_STEP = 1 / 240;

function hash(a: number, b: number): number {
  let h = (Math.imul(a, 374761393) + Math.imul(b, 668265263)) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177) | 0;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function glyphAt(col: number, row: number, tick: number): number {
  const digit = hash(col * 7 + tick * 13, row * 11 + tick * 3) < 0.3;
  const pick = hash(col * 131 + tick, row * 197 + tick * 7);
  return digit ? Math.floor(pick * 10) : 10 + Math.floor(pick * (GLYPHS.length - 10));
}

export interface PrismFieldRenderer {
  resize(width: number, height: number, dpr: number): void;
  inject(cssX: number, cssY: number, strength: number): void;
  setPointer(cssX: number, cssY: number, active: boolean): void;
  stepAndDraw(dt: number, seconds: number, dpr: number): void;
  dispose(): void;
}

export function createPrismFieldRenderer(canvas: HTMLCanvasElement): PrismFieldRenderer | null {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    preserveDrawingBuffer: false,
  });
  if (!gl || gl.isContextLost()) return null;

  const atlasCanvas = document.createElement("canvas");
  const atlasCtx = atlasCanvas.getContext("2d");
  if (!atlasCtx) return null;

  const prog = linkPrismProgram(gl, PRISM_FIELD_FRAG_SRC);
  if (!prog) return null;

  gl.useProgram(prog);
  const loc = {
    cells: gl.getUniformLocation(prog, "cells"),
    atlas: gl.getUniformLocation(prog, "atlas"),
    size: gl.getUniformLocation(prog, "size"),
    grid: gl.getUniformLocation(prog, "grid"),
    cellPixels: gl.getUniformLocation(prog, "cellPixels"),
    atlasCell: gl.getUniformLocation(prog, "atlasCell"),
    glyphCount: gl.getUniformLocation(prog, "glyphCount"),
    ink: gl.getUniformLocation(prog, "ink"),
    wave: gl.getUniformLocation(prog, "wave"),
    aura: gl.getUniformLocation(prog, "aura"),
    auraPhase: gl.getUniformLocation(prog, "auraPhase"),
    neb0: gl.getUniformLocation(prog, "neb0"),
    neb1: gl.getUniformLocation(prog, "neb1"),
    neb2: gl.getUniformLocation(prog, "neb2"),
    nebOpt: gl.getUniformLocation(prog, "nebOpt"),
    idleParams: gl.getUniformLocation(prog, "idleParams"),
    idleMetrics: gl.getUniformLocation(prog, "idleMetrics"),
  };

  const makeTex = (unit: number, filter: number): WebGLTexture | null => {
    const tex = gl.createTexture();
    if (!tex) return null;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  };

  let cellTex = makeTex(0, gl.NEAREST);
  const atlasTex = makeTex(1, gl.LINEAR);
  gl.uniform1i(loc.cells, 0);
  gl.uniform1i(loc.atlas, 1);
  gl.uniform4f(loc.idleMetrics, CELL_W, CELL_H, 1 / 100, 1 / 280);

  let cols = 1;
  let rows = 1;
  let cssW = 1;
  let cssH = 1;
  let atlasDpr = 0;
  let data = new Uint8Array(4);
  let height = new Float32Array(1);
  let velocity = new Float32Array(1);
  let glow = new Float32Array(1);
  let baseAlpha = new Float32Array(1);
  let baseGlyph = new Uint8Array(1);
  let accum = 0;
  let activeWave = false;
  let lastTick = -1;
  let ptrX = -9999;
  let ptrY = -9999;
  let ptrStrength = 0;
  let ptrActive = false;

  const buildAtlas = (dpr: number): void => {
    if (atlasDpr === dpr) return;
    const w = Math.ceil(CELL_W * dpr);
    const h = Math.ceil(CELL_H * dpr);
    atlasCanvas.width = w * GLYPHS.length;
    atlasCanvas.height = h;
    atlasCtx.setTransform(w / CELL_W, 0, 0, h / CELL_H, 0, 0);
    atlasCtx.clearRect(0, 0, CELL_W * GLYPHS.length, CELL_H);
    atlasCtx.font = `${FONT_SIZE}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
    atlasCtx.textBaseline = "middle";
    atlasCtx.textAlign = "center";
    atlasCtx.fillStyle = "#fff";
    for (let i = 0; i < GLYPHS.length; i++) {
      atlasCtx.fillText(GLYPHS[i] ?? "0", i * CELL_W + CELL_W / 2, CELL_H / 2);
    }
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, atlasTex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, atlasCanvas);
    gl.useProgram(prog);
    gl.uniform2f(loc.atlasCell, w, h);
    gl.uniform1f(loc.glyphCount, GLYPHS.length);
    atlasDpr = dpr;
  };

  const allocGrid = (w: number, h: number): void => {
    cssW = Math.max(1, w);
    cssH = Math.max(1, h);
    cols = Math.max(2, Math.ceil(cssW / CELL_W));
    rows = Math.max(2, Math.ceil(cssH / CELL_H));
    const n = cols * rows;
    data = new Uint8Array(n * 4);
    height = new Float32Array(n);
    velocity = new Float32Array(n);
    glow = new Float32Array(n);
    baseAlpha = new Float32Array(n);
    baseGlyph = new Uint8Array(n);

    for (let r = 0; r < rows; r++) {
      const y = (r + 0.5) * CELL_H;
      const ny = (y - cssH * 0.44) / Math.max(1, cssH * 0.5);
      for (let c = 0; c < cols; c++) {
        const x = (c + 0.5) * CELL_W;
        const nx = (x - cssW * 0.5) / Math.max(1, cssW * 0.5);
        const idx = r * cols + c;
        const dist = Math.hypot(nx * 0.85, ny * 1.05);
        const calm = 0.44 + 0.56 * Math.min(1, Math.max(0, (dist - 0.18) / 0.52));
        const edge =
          Math.min(1, c / 5, (cols - 1 - c) / 5) * Math.min(1, r / 4, (rows - 1 - r) / 4);
        baseAlpha[idx] = 0.145 * calm * (0.25 + 0.75 * edge);
        baseGlyph[idx] = glyphAt(c, r, 0);
      }
    }

    if (cellTex) gl.deleteTexture(cellTex);
    cellTex = makeTex(0, gl.NEAREST);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, cols, rows);
    lastTick = -1;
  };

  const stepWave = (): void => {
    let maxE = 0;
    const c2 = 140;
    const damp = 2.6;
    for (let r = 1; r < rows - 1; r++) {
      const rowOff = r * cols;
      for (let c = 1; c < cols - 1; c++) {
        const i = rowOff + c;
        const h0 = height[i] ?? 0;
        const lap =
          (height[i - 1] ?? 0) +
          (height[i + 1] ?? 0) +
          (height[i - cols] ?? 0) +
          (height[i + cols] ?? 0) -
          4 * h0;
        let vel = (velocity[i] ?? 0) + (c2 * lap - damp * (velocity[i] ?? 0)) * WAVE_STEP;
        let nh = (h0 + vel * WAVE_STEP) * (1 - 1.2 * WAVE_STEP);
        if (nh > 0.65) {
          nh = 0.65;
          vel *= 0.4;
        } else if (nh < -0.65) {
          nh = -0.65;
          vel *= 0.4;
        }
        velocity[i] = vel;
        height[i] = nh;
        const mag = Math.abs(nh);
        if (mag > maxE) maxE = mag;
        const g = Math.max(glow[i] ?? 0, mag * 0.7) * (1 - 2.2 * WAVE_STEP);
        glow[i] = g > 0.002 ? g : 0;
      }
    }
    if (maxE < 0.003) activeWave = false;
  };

  const packCells = (tick: number): void => {
    for (let r = 0; r < rows; r++) {
      const rowOff = r * cols;
      for (let c = 0; c < cols; c++) {
        const i = rowOff + c;
        const at = i * 4;
        const h0 = height[i] ?? 0;
        const mag = Math.min(1, Math.abs(h0) * 3.1);
        const glw = Math.min(1, glow[i] ?? 0);
        const waveAmt = Math.min(1, Math.max(mag, glw * 0.55));
        const alpha = Math.min(0.42, (baseAlpha[i] ?? 0.1) + waveAmt * 0.24);
        data[at] = waveAmt > 0.28 ? glyphAt(c, r, tick) : (baseGlyph[i] ?? 0);
        data[at + 1] = Math.round(alpha * 255);
        data[at + 2] = Math.round(waveAmt * 255);

        let packed = 0;
        if (waveAmt > 0.2 && r > 0 && r < rows - 1 && c > 0 && c < cols - 1) {
          const gx = (height[i + 1] ?? 0) - (height[i - 1] ?? 0);
          const gy = (height[i + cols] ?? 0) - (height[i - cols] ?? 0);
          const slope = Math.hypot(gx, gy) * 14;
          if (slope > 0.2) {
            const level = Math.min(7, Math.floor(slope * 3.5));
            const hue = ((Math.atan2(gy, gx) / TAU + 1) % 1) * 31;
            packed = (level << 5) | (Math.round(hue) & 31);
          }
        }
        data[at + 3] = packed;
      }
    }
  };

  return {
    resize(width: number, heightPx: number, dpr: number): void {
      allocGrid(width, heightPx);
      buildAtlas(dpr);
    },
    inject(cssX: number, cssY: number, strength: number): void {
      const cx = cssX / CELL_W;
      const cy = cssY / CELL_H;
      const rx = 5;
      const ry = 3;
      const rMin = Math.max(1, Math.floor(cy - ry));
      const rMax = Math.min(rows - 2, Math.ceil(cy + ry));
      const cMin = Math.max(1, Math.floor(cx - rx));
      const cMax = Math.min(cols - 2, Math.ceil(cx + rx));
      for (let r = rMin; r <= rMax; r++) {
        for (let c = cMin; c <= cMax; c++) {
          const dx = (c - cx) / rx;
          const dy = (r - cy) / ry;
          const d2 = dx * dx + dy * dy;
          if (d2 >= 1) continue;
          const fall = (1 - d2) * (1 - d2);
          const idx = r * cols + c;
          velocity[idx] = (velocity[idx] ?? 0) + strength * fall * 3.2;
          glow[idx] = Math.min(0.75, (glow[idx] ?? 0) + strength * fall * 0.25);
        }
      }
      activeWave = true;
    },
    setPointer(cssX: number, cssY: number, active: boolean): void {
      ptrX = cssX;
      ptrY = cssY;
      ptrActive = active;
    },
    stepAndDraw(dt: number, seconds: number, dpr: number): void {
      if (gl.isContextLost() || canvas.width < 1 || canvas.height < 1) return;
      buildAtlas(dpr);
      ptrStrength += ((ptrActive ? 1 : 0) - ptrStrength) * Math.min(1, dt * 8);

      if (activeWave) {
        accum = Math.min(0.05, accum + dt);
        let steps = 0;
        while (accum >= WAVE_STEP && steps < 10) {
          stepWave();
          accum -= WAVE_STEP;
          steps += 1;
        }
      }

      const tick = Math.floor(seconds * 2);
      const shouldUpload = activeWave || tick !== lastTick;
      if (shouldUpload) {
        packCells(tick);
        lastTick = tick;
      }

      const diag = Math.hypot(canvas.width, canvas.height);
      const lobes: Array<[number, number, number, number, number]> = [];
      const periods = [8.4, 10.8, 12.8];
      const phases = [0.35, 2.45, 4.55];
      const angles = [2.85, 0.52, 4.62];
      const hues = [0.04, 0.54, 0.8];
      for (let i = 0; i < 3; i++) {
        const raw = 0.5 + 0.5 * Math.sin((TAU * seconds) / (periods[i] ?? 10) + (phases[i] ?? 0));
        const env = raw * raw * (3 - 2 * raw);
        const str = 0.14 + 0.86 * env ** 1.3;
        const dir = i === 1 ? -1 : 1;
        const ang =
          (angles[i] ?? 0) +
          0.52 * Math.sin(seconds * (0.13 + i * 0.023) + i * 1.7) +
          dir * seconds * (0.045 + i * 0.006);
        const ring = 0.34 + 0.045 * Math.cos(seconds * (0.11 + i * 0.019) + i * 1.1);
        const lx = (0.5 + ring * 1.06 * Math.cos(ang)) * canvas.width;
        const ly = (0.5 + ring * 0.92 * Math.sin(ang)) * canvas.height;
        const lr = diag * (0.29 + 0.06 * str);
        const lh = ((hues[i] ?? 0) + 0.14 * Math.sin(seconds * 0.09 + i * 2.1) + 1) % 1;
        lobes.push([lx, ly, lr, str * 0.72, lh]);
      }

      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(prog);
      gl.uniform2f(loc.size, canvas.width, canvas.height);
      gl.uniform2f(loc.grid, cols, rows);
      gl.uniform2f(loc.cellPixels, CELL_W * dpr, CELL_H * dpr);
      gl.uniform3f(loc.ink, 0.72, 0.78, 0.88);
      gl.uniform3f(loc.wave, 0.45, 0.76, 1.0);
      gl.uniform4f(loc.aura, ptrX * dpr, ptrY * dpr, 165 * dpr, ptrStrength);
      gl.uniform1f(loc.auraPhase, seconds * 0.18);
      const [l0, l1, l2] = lobes;
      if (l0 && l1 && l2) {
        gl.uniform4f(loc.neb0, l0[0], l0[1], l0[2], l0[3]);
        gl.uniform4f(loc.neb1, l1[0], l1[1], l1[2], l1[3]);
        gl.uniform4f(loc.neb2, l2[0], l2[1], l2[2], l2[3]);
        gl.uniform4f(loc.nebOpt, l0[4], l1[4], l2[4], 0.56);
      }
      const breathPhase = (TAU * seconds) / 10.5;
      gl.uniform4f(loc.idleParams, seconds * 8, Math.cos(breathPhase), Math.sin(breathPhase), 1);

      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, cellTex);
      if (shouldUpload) {
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, cols, rows, gl.RGBA, gl.UNSIGNED_BYTE, data);
      }
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose(): void {
      gl.deleteProgram(prog);
      if (cellTex) gl.deleteTexture(cellTex);
      if (atlasTex) gl.deleteTexture(atlasTex);
    },
  };
}
