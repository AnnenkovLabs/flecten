import {
  DataArrayTexture,
  LinearFilter,
  LinearMipmapLinearFilter,
  RedFormat,
  RepeatWrapping,
  UnsignedByteType,
} from "three";
import { TEXTURES } from "./builder";
import { seeded } from "./geometry";

const SIZE = 1024;
type Draw = (g: CanvasRenderingContext2D, random: () => number) => void;

/** Draws a mark and its wrapped copies so the tile has no seam. */
function wrapped(x: number, y: number, reach: number, mark: (x: number, y: number) => void): void {
  for (const dx of [-SIZE, 0, SIZE]) {
    for (const dy of [-SIZE, 0, SIZE]) {
      if (x + dx > -reach && x + dx < SIZE + reach && y + dy > -reach && y + dy < SIZE + reach)
        mark(x + dx, y + dy);
    }
  }
}

function speckle(
  g: CanvasRenderingContext2D,
  random: () => number,
  count: number,
  radius: number,
  alpha: number,
): void {
  for (let i = 0; i < count; i++) {
    const tone = random() > 0.5 ? 255 : 90;
    g.fillStyle = `rgba(${tone},${tone},${tone},${alpha * random()})`;
    const r = radius * (0.4 + random());
    wrapped(random() * SIZE, random() * SIZE, r, (x, y) => g.fillRect(x, y, r, r));
  }
}

/** Long wavy growth lines along u, swelling around the knots. */
function growth(
  g: CanvasRenderingContext2D,
  random: () => number,
  count: number,
  knots: ReadonlyArray<readonly [number, number]>,
): void {
  let y = 0;
  for (let i = 0; i < count; i++) {
    y += (SIZE / count) * (0.3 + random() * 1.4);
    const phase = random() * 6.28;
    const amp = 2 + random() * 8;
    const tone = random() > 0.28 ? 60 : 255;
    g.strokeStyle = `rgba(${tone},${tone},${tone},${0.07 + random() * random() * 0.34})`;
    g.lineWidth = 0.8 + random() * random() * 9;
    for (const offset of [-SIZE, 0, SIZE]) {
      g.beginPath();
      for (let x = 0; x <= SIZE; x += 8) {
        let at =
          y +
          offset +
          Math.sin((x / SIZE) * Math.PI * 2 + phase) * amp +
          Math.sin((x / SIZE) * Math.PI * 6 + phase * 2) * amp * 0.3;
        for (const [kx, ky] of knots) {
          const dy = at - ky;
          at += Math.sign(dy) * 26 * Math.exp(-(((x - kx) / 70) ** 2) - (dy / 46) ** 2);
        }
        g.lineTo(x, at);
      }
      g.stroke();
    }
  }
}

function pores(g: CanvasRenderingContext2D, random: () => number): void {
  g.fillStyle = "rgba(50,50,50,0.2)";
  for (let i = 0; i < 7000; i++) g.fillRect(random() * SIZE, random() * SIZE, 4 + random() * 12, 1);
}

const paper: Draw = (g, random) => {
  speckle(g, random, 5000, 5, 0.05);
  speckle(g, random, 40000, 1.6, 0.12);
};

const wood: Draw = (g, random) => {
  growth(g, random, 190, []);
  pores(g, random);
};

const plaster: Draw = (g, random) => {
  // Faint trowel strokes; anything large and dark would read as a stain.
  g.lineCap = "round";
  for (let i = 0; i < 420; i++) {
    const x = random() * SIZE;
    const y = random() * SIZE;
    const a = random() * 3.14;
    const length = 30 + random() * 90;
    g.strokeStyle = random() > 0.5 ? "rgba(255,255,255,0.05)" : "rgba(80,80,80,0.035)";
    g.lineWidth = 6 + random() * 20;
    wrapped(x, y, 120, (px, py) => {
      g.beginPath();
      g.moveTo(px, py);
      g.quadraticCurveTo(
        px + Math.cos(a) * length * 0.5,
        py + Math.sin(a) * length * 0.5 + 12,
        px + Math.cos(a) * length,
        py + Math.sin(a) * length,
      );
      g.stroke();
    });
  }
  speckle(g, random, 30000, 2.2, 0.14);
};

const wool: Draw = (g, random) => {
  // Stocking stitch: columns of paired slanted loops.
  const cell = 64;
  g.lineCap = "round";
  for (let row = -1; row <= SIZE / (cell * 0.75); row++) {
    for (let col = 0; col <= SIZE / cell; col++) {
      const x = col * cell;
      const y = row * cell * 0.75 - ((row * cell * 0.75) % 1);
      for (const side of [-1, 1]) {
        g.strokeStyle = "rgba(255,255,255,0.5)";
        g.lineWidth = 19;
        g.beginPath();
        g.moveTo(x + 32 + side * 20, y + 4);
        g.quadraticCurveTo(x + 32 + side * 20, y + 28, x + 32 + side * 7, y + 40);
        g.stroke();
        g.strokeStyle = "rgba(50,50,50,0.32)";
        g.lineWidth = 4;
        g.beginPath();
        g.moveTo(x + 32 + side * 31, y + 8);
        g.quadraticCurveTo(x + 32 + side * 30, y + 34, x + 32 + side * 16, y + 46);
        g.stroke();
      }
    }
  }
  speckle(g, random, 26000, 2, 0.2);
};

/** The table top: four planks of one tree, knots, rings left by mugs and years of small scratches. */
const top: Draw = (g, random) => {
  const perMetre = SIZE / 1.6;
  const row = (z: number): number => (z * perMetre + SIZE) % SIZE;
  const knots = [
    [perMetre * 1.27, row(0.07)],
    [perMetre * 0.3, row(-0.21)],
    [perMetre * 0.55, row(0.25)],
  ] as const;
  const seams = [-0.3, -0.145, 0.005, 0.16, 0.31].map(row);
  seams.forEach((y, i) => {
    g.fillStyle = i % 2 ? "rgba(255,255,255,0.11)" : "rgba(40,40,40,0.08)";
    g.fillRect(0, y, SIZE, 0.152 * perMetre);
  });
  growth(g, random, 150, knots);
  // Broad darker bands of heartwood, so the grain reads from the seat.
  growth(g, random, 34, knots);
  pores(g, random);
  for (const [x, y] of knots) {
    for (let r = 12; r > 1; r -= 2.5) {
      g.fillStyle = "rgba(55,55,55,0.09)";
      g.beginPath();
      g.ellipse(x, y, r * 1.9, r, 0.08, 0, Math.PI * 2);
      g.fill();
    }
  }
  for (const y of seams) {
    g.fillStyle = "rgba(30,30,30,0.55)";
    g.fillRect(0, y - 1, SIZE, 2.4);
    g.fillStyle = "rgba(255,255,255,0.3)";
    g.fillRect(0, y + 1.6, SIZE, 1.6);
  }
  for (const [x, z, r] of [
    [-0.38, 0.13, 0.044],
    [-0.342, 0.155, 0.044],
    [0.46, -0.2, 0.038],
  ] as const) {
    g.strokeStyle = "rgba(60,60,60,0.11)";
    g.lineWidth = 4;
    wrapped((x * perMetre + SIZE) % SIZE, row(z), 40, (px, py) => {
      g.beginPath();
      g.arc(px, py, r * perMetre, 0.4, 5.6);
      g.stroke();
    });
  }
  for (let i = 0; i < 240; i++) {
    const x = random() * SIZE;
    const y = random() * SIZE;
    g.strokeStyle = random() > 0.4 ? "rgba(255,255,255,0.2)" : "rgba(50,50,50,0.16)";
    g.lineWidth = 0.9;
    g.beginPath();
    g.moveTo(x, y);
    g.lineTo(x + (random() - 0.5) * 80, y + (random() - 0.5) * 22);
    g.stroke();
  }
};

const LAYERS: Record<keyof typeof TEXTURES, Draw> = { paper, wood, plaster, wool, top };

let made: ReturnType<typeof draw> | undefined;
/** Greyscale multipliers drawn once and shared. Colour comes from the vertices and light from the bake. */
export const grains = (): ReturnType<typeof draw> => (made ??= draw());

function draw(): { map: DataArrayTexture; means: number[] } {
  const layers = Object.keys(TEXTURES).length;
  const data = new Uint8Array(SIZE * SIZE * layers);
  const means: number[] = [];
  const element = document.createElement("canvas");
  element.width = element.height = SIZE;
  const g = element.getContext("2d", { willReadFrequently: true })!;
  for (const [name, layer] of Object.entries(TEXTURES)) {
    g.fillStyle = "rgb(206,206,206)";
    g.fillRect(0, 0, SIZE, SIZE);
    LAYERS[name as keyof typeof TEXTURES](g, seeded(layer + 2));
    const rgba = g.getImageData(0, 0, SIZE, SIZE).data;
    let sum = 0;
    for (let i = 0; i < SIZE * SIZE; i++) {
      data[layer * SIZE * SIZE + i] = rgba[i * 4]!;
      sum += rgba[i * 4]!;
    }
    means[layer] = sum / (SIZE * SIZE) / 255;
  }
  const map = new DataArrayTexture(data, SIZE, SIZE, layers);
  map.format = RedFormat;
  map.type = UnsignedByteType;
  map.wrapS = map.wrapT = RepeatWrapping;
  map.magFilter = LinearFilter;
  map.minFilter = LinearMipmapLinearFilter;
  map.generateMipmaps = true;
  map.anisotropy = 8;
  map.needsUpdate = true;
  return { map, means };
}
