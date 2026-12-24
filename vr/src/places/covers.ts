/** Every book's cover on one picture: a grid of felt cells with the titles on them. */
import { CanvasTexture, LinearMipmapLinearFilter, SRGBColorSpace } from "three";
import { fit, GRAPHITE, INK, SANS, stitch, whenFonts, wrap } from "../surface";
import { feltTile } from "../surface/textures";

export const CELLS = { columns: 6, rows: 3, width: 256, height: 346 } as const;
const WIDTH = CELLS.columns * CELLS.width;
/** A strip of white under the cells, for faces that are one colour. */
const HEIGHT = CELLS.rows * CELLS.height + 6;
export const WHITE: readonly [u: number, v: number] = [4 / WIDTH, 3 / HEIGHT];

/** Cover felts of the palette, each with the ink that reads on it. */
export const FELTS = [
  { felt: "#e8a45c", ink: GRAPHITE },
  { felt: "#9dbd87", ink: GRAPHITE },
  { felt: "#b7a1e8", ink: GRAPHITE },
  { felt: "#ee8b79", ink: GRAPHITE },
  { felt: "#4b3e58", ink: INK },
  { felt: "#35505f", ink: INK },
  { felt: "#74452f", ink: INK },
  { felt: "#6d2f40", ink: INK },
] as const;
export type Felt = { felt: string; ink: string };

/** A chat keeps its colour: a hash of its id (FNV-1a) picks it. */
export function feltOf(id: string): Felt {
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i++) hash = Math.imul(hash ^ id.charCodeAt(i), 0x01000193);
  return FELTS[(hash >>> 0) % FELTS.length]!;
}

/** The corners of a cell as texture coordinates: left, bottom, right, top. */
export function cellUv(cell: number): [number, number, number, number] {
  const x = (cell % CELLS.columns) * CELLS.width;
  const y = Math.floor(cell / CELLS.columns) * CELLS.height;
  return [
    (x + 1) / WIDTH,
    1 - (y + CELLS.height - 1) / HEIGHT,
    (x + CELLS.width - 1) / WIDTH,
    1 - (y + 1) / HEIGHT,
  ];
}

/** The blank book has no title: a stitched cross says a new one begins here. */
function plus(g: CanvasRenderingContext2D, x: number, y: number): void {
  g.strokeStyle = GRAPHITE;
  g.lineCap = "round";
  g.lineWidth = 3;
  g.setLineDash([7, 6]);
  g.beginPath();
  g.arc(x, y, 34, 0, Math.PI * 2);
  g.stroke();
  g.setLineDash([]);
  g.lineWidth = 8;
  g.beginPath();
  g.moveTo(x - 16, y);
  g.lineTo(x + 16, y);
  g.moveTo(x, y - 16);
  g.lineTo(x, y + 16);
  g.stroke();
}

export function createAtlas() {
  const canvas = document.createElement("canvas");
  canvas.width = WIDTH;
  canvas.height = HEIGHT;
  const g = canvas.getContext("2d")!;
  g.fillStyle = "#ffffff";
  g.fillRect(0, 0, WIDTH, HEIGHT);
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 8;
  texture.minFilter = LinearMipmapLinearFilter;
  const painted = new Map<number, [Felt, string, string]>();

  /** One cover, drawn in millimetres: 170 by 230. */
  function draw(cell: number, { felt, ink }: Felt, title: string, when: string): void {
    const scale = CELLS.width / 170;
    const h = CELLS.height / scale;
    g.save();
    g.translate(
      (cell % CELLS.columns) * CELLS.width,
      Math.floor(cell / CELLS.columns) * CELLS.height,
    );
    g.beginPath();
    g.rect(0, 0, CELLS.width, CELLS.height);
    g.clip();
    g.fillStyle = felt;
    g.fillRect(0, 0, CELLS.width, CELLS.height);
    g.fillStyle = g.createPattern(feltTile(), "repeat")!;
    g.fillRect(0, 0, CELLS.width, CELLS.height);
    g.scale(scale, scale);
    const warm = g.createLinearGradient(0, 0, 60, h);
    warm.addColorStop(0, "rgba(255,226,190,0.16)");
    warm.addColorStop(1, "rgba(20,8,20,0.2)");
    g.fillStyle = warm;
    g.fillRect(0, 0, 170, h);
    // The groove beside the spine.
    g.fillStyle = "rgba(20,8,16,0.3)";
    g.fillRect(11, 0, 2.4, h);
    g.fillStyle = "rgba(255,236,210,0.22)";
    g.fillRect(13.4, 0, 1.4, h);
    stitch(g, 20, 9, 141, h - 18, ink === INK ? "rgba(232,164,92,0.9)" : "rgba(27,26,32,0.5)");
    g.fillStyle = ink;
    g.textAlign = "center";
    g.textBaseline = "middle";
    if (title) {
      // Large, and smaller only as far as the longest word needs to stay whole.
      g.font = `800 25px ${SANS}`;
      const widest = Math.max(...title.split(" ").map((word) => g.measureText(word).width));
      const size = Math.max(19, Math.min(25, (25 * 134) / widest));
      g.font = `800 ${size}px ${SANS}`;
      const middle = when ? h / 2 - 10 : h / 2;
      const rows = wrap(g, title, 135, 4);
      rows.forEach((row, i) => {
        g.fillText(fit(g, row, 136), 90.5, middle + 1 + (i - (rows.length - 1) / 2) * size * 1.16);
      });
      g.font = `800 22px ${SANS}`;
      if (when) g.fillText(when, 90.5, h - 29, 128);
    } else plus(g, 90.5, h * 0.34);
    g.restore();
    texture.needsUpdate = true;
  }

  whenFonts(() => {
    for (const [cell, [felt, title, when]] of painted) draw(cell, felt, title, when);
  });

  return {
    texture,
    /** `when` stands small at the foot. False when the cell already shows this. */
    paint(cell: number, felt: Felt, title: string, when = ""): boolean {
      const was = painted.get(cell);
      if (was && was[0] === felt && was[1] === title && was[2] === when) return false;
      painted.set(cell, [felt, title, when]);
      draw(cell, felt, title, when);
      return true;
    },
  };
}
export type Atlas = ReturnType<typeof createAtlas>;
