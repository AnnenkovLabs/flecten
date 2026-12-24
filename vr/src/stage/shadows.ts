import * as THREE from "three";

export interface Footprint {
  x: number;
  z: number;
  /** Half extents on the table. */
  w: number;
  d: number;
  /** How far above the table the thing hangs. */
  lift: number;
}

const MAX = 64;

/** Every contact shadow in one draw call: soft quads lying on the table. */
export function createShadows() {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const context = canvas.getContext("2d")!;
  const fade = context.createRadialGradient(32, 32, 4, 32, 32, 32);
  fade.addColorStop(0, "rgba(255,255,255,1)");
  fade.addColorStop(0.55, "rgba(255,255,255,0.6)");
  fade.addColorStop(1, "rgba(255,255,255,0)");
  context.fillStyle = fade;
  context.fillRect(0, 0, 64, 64);

  const geometry = new THREE.BufferGeometry();
  const position = new THREE.BufferAttribute(new Float32Array(MAX * 12), 3);
  const colour = new THREE.BufferAttribute(new Float32Array(MAX * 16), 4);
  const uv = new Float32Array(MAX * 8);
  const index: number[] = [];
  for (let i = 0; i < MAX; i++) {
    uv.set([0, 0, 1, 0, 1, 1, 0, 1], i * 8);
    index.push(i * 4, i * 4 + 2, i * 4 + 1, i * 4, i * 4 + 3, i * 4 + 2);
  }
  geometry.setAttribute("position", position);
  geometry.setAttribute("color", colour);
  geometry.setAttribute("uv", new THREE.BufferAttribute(uv, 2));
  geometry.setIndex(index);
  const material = new THREE.MeshBasicMaterial({
    map: new THREE.CanvasTexture(canvas),
    vertexColors: true,
    transparent: true,
    depthWrite: false,
  });
  const mesh = new THREE.Mesh(geometry, material);
  mesh.frustumCulled = false;
  mesh.raycast = () => {};

  return {
    mesh,
    set(list: Footprint[]): void {
      const count = Math.min(MAX, list.length);
      for (let i = 0; i < count; i++) {
        const { x, z, w, d, lift } = list[i]!;
        const spread = 1 + Math.max(0, lift) * 1.2;
        const [a, b] = [w * spread, d * spread];
        position.array.set(
          [x - a, 0.001, z - b, x + a, 0.001, z - b, x + a, 0.001, z + b, x - a, 0.001, z + b],
          i * 12,
        );
        const alpha = 0.45 * Math.max(0.2, 1 - lift * 2.4);
        for (let v = 0; v < 4; v++) colour.array.set([0.05, 0.03, 0.05, alpha], i * 16 + v * 4);
      }
      position.needsUpdate = colour.needsUpdate = true;
      geometry.setDrawRange(0, count * 6);
    },
    dispose(): void {
      material.map!.dispose();
      material.dispose();
      geometry.dispose();
      mesh.removeFromParent();
    },
  };
}
