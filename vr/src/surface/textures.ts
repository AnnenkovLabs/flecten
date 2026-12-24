/** Shared grain and light: one felt tile, one walnut, one matcap, made once. */
import { CanvasTexture, MeshMatcapMaterial, RepeatWrapping, SRGBColorSpace } from "three";

function canvas(
  width: number,
  height: number,
  draw: (g: CanvasRenderingContext2D) => void,
): HTMLCanvasElement {
  const element = document.createElement("canvas");
  element.width = width;
  element.height = height;
  draw(element.getContext("2d")!);
  return element;
}

/** A fixed pseudo random run, so the grain is the same every time. */
function noise(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state * 16807) % 2147483647;
    return state / 2147483647;
  };
}

let felt: HTMLCanvasElement | undefined;
/** Wool fibres on a clear ground, about 80 mm across at 3.2 pixels per millimetre. */
export function feltTile(): HTMLCanvasElement {
  felt ??= canvas(256, 256, (g) => {
    const random = noise(7);
    g.lineCap = "round";
    for (let i = 0; i < 2600; i++) {
      const [x, y, angle, length] = [
        random() * 256,
        random() * 256,
        random() * Math.PI,
        2 + random() * 6,
      ];
      g.strokeStyle = random() < 0.5 ? "rgba(255,228,240,0.085)" : "rgba(0,0,0,0.2)";
      g.lineWidth = 0.7 + random() * 1.3;
      // Drawn on all sides it crosses, so the tile has no seam.
      for (const dx of [-256, 0, 256]) {
        for (const dy of [-256, 0, 256]) {
          g.beginPath();
          g.moveTo(x + dx, y + dy);
          g.lineTo(x + dx + Math.cos(angle) * length, y + dy + Math.sin(angle) * length);
          g.stroke();
        }
      }
    }
  });
  return felt;
}

/** Long streaks of walnut; `u` runs along a rail. */
function walnut(): CanvasTexture {
  const map = new CanvasTexture(
    canvas(512, 128, (g) => {
      const random = noise(23);
      g.fillStyle = "#b9916e";
      g.fillRect(0, 0, 512, 128);
      for (let i = 0; i < 170; i++) {
        const y = random() * 128;
        const wave = 1 + random() * 3;
        const turns = 1 + Math.floor(random() * 3);
        g.strokeStyle =
          random() < 0.7
            ? `rgba(52,30,16,${0.14 + random() * 0.3})`
            : `rgba(255,226,180,${0.14 + random() * 0.22})`;
        g.lineWidth = 0.6 + random() * 2.6;
        g.beginPath();
        for (let x = 0; x <= 512; x += 16)
          g.lineTo(x, y + Math.sin((x / 512) * Math.PI * 2 * turns + i) * wave);
        g.stroke();
      }
    }),
  );
  map.wrapS = map.wrapT = RepeatWrapping;
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 4;
  return map;
}

/** Warm lamp from above left, a little snow light from the lower right. */
function lamp(): CanvasTexture {
  const map = new CanvasTexture(
    canvas(128, 128, (g) => {
      g.fillStyle = "#4a3c40";
      g.fillRect(0, 0, 128, 128);
      const warm = g.createRadialGradient(46, 26, 0, 58, 50, 90);
      warm.addColorStop(0, "#fff6e2");
      warm.addColorStop(0.45, "#e2c9a8");
      warm.addColorStop(1, "#6a5450");
      g.fillStyle = warm;
      g.beginPath();
      g.arc(64, 64, 64, 0, Math.PI * 2);
      g.fill();
      const snow = g.createRadialGradient(106, 94, 0, 106, 94, 42);
      snow.addColorStop(0, "rgba(130,156,214,0.5)");
      snow.addColorStop(1, "rgba(130,156,214,0)");
      g.fillStyle = snow;
      g.fillRect(0, 0, 128, 128);
    }),
  );
  map.colorSpace = SRGBColorSpace;
  return map;
}

let wood: MeshMatcapMaterial | undefined;
/** The frame material. */
export function woodMaterial(): MeshMatcapMaterial {
  wood ??= new MeshMatcapMaterial({
    color: 0xc59a72,
    matcap: lamp(),
    map: walnut(),
    vertexColors: true,
    toneMapped: false,
  });
  return wood;
}
