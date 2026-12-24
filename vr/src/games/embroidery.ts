// Needlework on a canvas: linen, cross-stitched numbers and satin-stitched words.

export const SIZE = 512;

export interface Cloth {
  canvas: HTMLCanvasElement;
  g: CanvasRenderingContext2D;
  /** Redraws the linen, then the number, the word and a ring of `of` knots with `done` of them filled. */
  stitch(number: string, word: string, ring?: { done: number; of: number }, thread?: string): void;
}

const canvasOf = (width: number, height: number): [HTMLCanvasElement, CanvasRenderingContext2D] => {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  return [canvas, canvas.getContext("2d", { willReadFrequently: true })!];
};

export function createCloth(): Cloth {
  const [canvas, g] = canvasOf(SIZE, SIZE);
  const [, grid] = canvasOf(36, 22);
  const linen = (): void => {
    g.fillStyle = "#efe3cf";
    g.fillRect(0, 0, SIZE, SIZE);
    g.strokeStyle = "rgba(150,118,82,0.16)";
    g.lineWidth = 2;
    g.beginPath();
    for (let i = 4; i < SIZE; i += 8) {
      g.moveTo(i, 0);
      g.lineTo(i, SIZE);
      g.moveTo(0, i);
      g.lineTo(SIZE, i);
    }
    g.stroke();
  };
  const cross = (x: number, y: number, size: number, thread: string): void => {
    const s = size * 0.42;
    g.lineCap = "round";
    for (const [width, colour, lift] of [
      [size * 0.34, "rgba(70,40,30,0.3)", 3],
      [size * 0.3, thread, 0],
      [size * 0.07, "rgba(255,246,230,0.45)", -2],
    ] as const) {
      g.strokeStyle = colour;
      g.lineWidth = width;
      g.beginPath();
      g.moveTo(x - s, y - s + lift);
      g.lineTo(x + s, y + s + lift);
      g.moveTo(x + s, y - s + lift);
      g.lineTo(x - s, y + s + lift);
      g.stroke();
    }
  };
  return {
    canvas,
    g,
    stitch(number, word, ring, thread = "#5c3f9c") {
      linen();
      grid.clearRect(0, 0, 36, 22);
      grid.font = "800 24px Nunito, system-ui, sans-serif";
      grid.textAlign = "center";
      grid.fillStyle = "#000";
      grid.fillText(number, 18, 20, 34);
      const pixels = grid.getImageData(0, 0, 36, 22).data;
      // With no word below it, the number fills the hoop.
      const cell = word ? 12 : 15.5;
      for (let row = 0; row < 22; row++) {
        for (let col = 0; col < 36; col++) {
          if (pixels[(row * 36 + col) * 4 + 3]! > 120)
            cross(SIZE / 2 + (col - 17.5) * cell, (word ? 88 : 96) + row * cell, cell, thread);
        }
      }
      if (word) {
        g.font = "800 80px Nunito, system-ui, sans-serif";
        g.textAlign = "center";
        g.fillStyle = "#c2603c";
        g.fillText(word, SIZE / 2, 414, 340);
        g.setLineDash([9, 7]);
        g.lineWidth = 2.5;
        g.strokeStyle = "rgba(255,240,220,0.8)";
        g.strokeText(word, SIZE / 2, 414, 340);
        g.setLineDash([]);
      }
      for (let i = 0; ring && i < ring.of; i++) {
        const angle = (i / ring.of) * Math.PI * 2 - Math.PI / 2;
        const x = SIZE / 2 + Math.cos(angle) * 214;
        const y = SIZE / 2 + Math.sin(angle) * 214;
        g.beginPath();
        g.arc(x, y, 19, 0, Math.PI * 2);
        g.fillStyle = i < ring.done ? "#d9892f" : "rgba(150,118,82,0.3)";
        g.fill();
      }
    },
  };
}
