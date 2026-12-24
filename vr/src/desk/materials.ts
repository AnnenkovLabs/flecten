import {
  BufferAttribute,
  type BufferGeometry,
  CanvasTexture,
  Mesh,
  MeshBasicMaterial,
  MeshMatcapMaterial,
  PlaneGeometry,
  SRGBColorSpace,
} from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { woodMaterial } from "../surface";

/**
 * Table objects need no scene lights: one painted matcap (warm lamp from above left, blue snow
 * light from behind) shades wood, wool, brass and clay, and costs nothing on the headset.
 */
function paint(
  size: number,
  draw: (g: CanvasRenderingContext2D, size: number) => void,
): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  draw(canvas.getContext("2d")!, size);
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  return texture;
}

function ball(g: CanvasRenderingContext2D, s: number, shine: number): void {
  g.fillStyle = "#4b4350";
  g.fillRect(0, 0, s, s);
  const lamp = g.createRadialGradient(s * 0.36, s * 0.28, 0, s * 0.45, s * 0.42, s * 0.72);
  lamp.addColorStop(0, "#fff6e6");
  lamp.addColorStop(0.45, "#e9d6c2");
  lamp.addColorStop(1, "#6a5a5e");
  g.fillStyle = lamp;
  g.beginPath();
  g.arc(s / 2, s / 2, s / 2, 0, Math.PI * 2);
  g.fill();
  const snow = g.createRadialGradient(s * 0.82, s * 0.7, 0, s * 0.82, s * 0.7, s * 0.34);
  snow.addColorStop(0, "rgba(130,156,214,0.55)");
  snow.addColorStop(1, "rgba(130,156,214,0)");
  g.fillStyle = snow;
  g.fillRect(0, 0, s, s);
  if (shine <= 0) return;
  const spot = g.createRadialGradient(s * 0.35, s * 0.26, 0, s * 0.35, s * 0.26, s * 0.16);
  spot.addColorStop(0, `rgba(255,246,220,${shine})`);
  spot.addColorStop(1, "rgba(255,246,220,0)");
  g.fillStyle = spot;
  g.fillRect(0, 0, s, s);
}

let soft: CanvasTexture | undefined;
let glint: CanvasTexture | undefined;
const made = new Map<string, MeshMatcapMaterial>();

/** Matte by default; `shine` for brass. One material per colour. */
export function matte(color: number, shine = 0): MeshMatcapMaterial {
  const key = `${color}:${shine}`;
  let material = made.get(key);
  if (!material) {
    let matcap: CanvasTexture;
    if (shine > 0) {
      glint ??= paint(128, (g, s) => ball(g, s, shine));
      matcap = glint;
    } else {
      soft ??= paint(128, (g, s) => ball(g, s, 0));
      matcap = soft;
    }
    material = new MeshMatcapMaterial({ color, matcap });
    made.set(key, material);
  }
  return material;
}

/** Fine speckle for wool and felt; multiplies the colour. */
export function fuzz(color: number): MeshMatcapMaterial {
  const material = matte(color).clone();
  const map = paint(64, (g, s) => {
    const image = g.createImageData(s, s);
    for (let i = 0; i < image.data.length; i += 4) {
      const value = 214 + Math.random() * 41;
      image.data[i] = image.data[i + 1] = image.data[i + 2] = value;
      image.data[i + 3] = 255;
    }
    g.putImageData(image, 0, 0);
  });
  map.wrapS = map.wrapT = 1000;
  map.repeat.set(3, 3);
  material.map = map;
  return material;
}

let blot: CanvasTexture | undefined;

/** The soft dark patch under a thing that stands on the table. Width and depth in metres. */
export function contactShadow(width: number, depth: number, strength = 0.42): Mesh {
  blot ??= paint(128, (g, s) => {
    g.filter = `blur(${s * 0.11}px)`;
    g.fillStyle = "#000";
    g.beginPath();
    g.roundRect(s * 0.2, s * 0.2, s * 0.6, s * 0.6, s * 0.14);
    g.fill();
  });
  const mesh = new Mesh(
    new PlaneGeometry(width * 1.5, depth * 1.5),
    new MeshBasicMaterial({ map: blot, transparent: true, opacity: strength, depthWrite: false }),
  );
  mesh.rotation.x = -Math.PI / 2;
  mesh.position.y = 0.001;
  mesh.renderOrder = -1;
  return mesh;
}

/** The kit's walnut on any solid: foot, stand, tray. */
export function walnut(geometry: BufferGeometry): Mesh {
  const count = geometry.getAttribute("position").count;
  geometry.setAttribute("color", new BufferAttribute(new Float32Array(count * 3).fill(1), 3));
  return new Mesh(geometry, woodMaterial());
}

/** A soft edged walnut bar, in metres. */
export const plank = (width: number, height: number, depth: number): Mesh =>
  walnut(new RoundedBoxGeometry(width, height, depth, 3, Math.min(height, depth) * 0.3));
