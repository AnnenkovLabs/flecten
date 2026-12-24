import {
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  Color,
  Group,
  Mesh,
  MeshBasicMaterial,
  MeshLambertMaterial,
  PlaneGeometry,
  Points,
  RepeatWrapping,
  ShaderMaterial,
  SRGBColorSpace,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { seeded, softBox } from "./geometry";
import { FINISH } from "./glsl";
import {
  CLOCK,
  FAR_YAW,
  FIREPLACE,
  LAPTOP,
  MUG,
  onFarWall,
  SEAT,
  SEAT_HEIGHT,
  TABLE,
  WINDOW,
} from "./layout";

/** The two closed casements of the window. */
export function createSashes(): Group {
  const group = new Group();
  const width = (WINDOW.u1 - WINDOW.u0) / 2;
  const height = WINDOW.y1 - WINDOW.y0;
  const material = new MeshLambertMaterial({ color: 0x8a6044 });
  for (const side of [1, -1]) {
    const bar = (x: number, y: number, w: number, h: number): BufferGeometry =>
      mergeGeometries(softBox(w, h, 0.035, 0.012, 2))!.translate(side * x, y, 0);
    const frame = mergeGeometries([
      bar(0.024, height / 2, 0.048, height),
      bar(width - 0.018, height / 2, 0.036, height),
      bar(width / 2, 0.03, width, 0.06),
      bar(width / 2, height - 0.024, width, 0.048),
      bar(width / 2, height * 0.58, width, 0.024),
    ])!;
    const hinge = new Group();
    const [x, z] = onFarWall(side > 0 ? WINDOW.u0 : WINDOW.u1, -0.1);
    hinge.position.set(x, WINDOW.y0, z);
    hinge.add(new Mesh(frame, material));
    hinge.rotation.y = FAR_YAW;
    group.add(hinge);
  }
  return group;
}

/** Ice ferns painted once: soft haze and branching needles that start in a corner and die out. */
function frostTexture(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 1024;
  canvas.height = Math.round((1024 * (WINDOW.y1 - WINDOW.y0)) / (WINDOW.u1 - WINDOW.u0));
  const g = canvas.getContext("2d")!;
  const random = seeded(23);
  const branch = (
    x: number,
    y: number,
    angle: number,
    length: number,
    width: number,
    depth: number,
  ): void => {
    const ex = x + Math.cos(angle) * length;
    const ey = y + Math.sin(angle) * length;
    g.strokeStyle = `rgba(214,228,255,${0.1 + depth * 0.07})`;
    g.lineWidth = width;
    g.beginPath();
    g.moveTo(x, y);
    g.quadraticCurveTo(
      (x + ex) / 2 + (random() - 0.5) * length * 0.25,
      (y + ey) / 2 + (random() - 0.5) * length * 0.25,
      ex,
      ey,
    );
    g.stroke();
    if (depth === 0) return;
    for (let k = 1; k <= 3; k++) {
      const at = k / 3.6;
      for (const side of [-1, 1])
        branch(
          x + (ex - x) * at,
          y + (ey - y) * at,
          angle + side * (0.7 + random() * 0.4),
          length * (0.5 - at * 0.2),
          width * 0.6,
          depth - 1,
        );
    }
  };
  const { width, height } = canvas;
  for (const [cx, cy, size] of [
    [0, height, 1],
    [width, height, 0.85],
    [0, 0, 0.55],
    [width, 0, 0.65],
  ] as const) {
    const reach = 190 * size;
    const haze = g.createRadialGradient(cx, cy, 0, cx, cy, reach);
    haze.addColorStop(0, "rgba(190,208,255,0.6)");
    haze.addColorStop(0.5, "rgba(190,208,255,0.2)");
    haze.addColorStop(1, "rgba(190,208,255,0)");
    g.fillStyle = haze;
    g.fillRect(cx - reach, cy - reach, reach * 2, reach * 2);
    const inward = Math.atan2(height / 2 - cy, width / 2 - cx);
    for (let i = 0; i < 9; i++)
      branch(cx, cy, inward + (i / 8 - 0.5) * 1.9, reach * (0.35 + random() * 0.45), 3, 2);
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

/** Frost in the outer corners of the window, just inside the glass. */
export function createFrost(): Mesh {
  const geometry = new PlaneGeometry(WINDOW.u1 - WINDOW.u0, WINDOW.y1 - WINDOW.y0);
  const mesh = new Mesh(
    geometry,
    new MeshBasicMaterial({
      map: frostTexture(),
      transparent: true,
      depthWrite: false,
      toneMapped: false,
    }),
  );
  const [x, z] = onFarWall((WINDOW.u0 + WINDOW.u1) / 2, -0.078);
  mesh.position.set(x, (WINDOW.y0 + WINDOW.y1) / 2, z);
  mesh.rotation.y = FAR_YAW;
  mesh.renderOrder = 1;
  return mesh;
}

/** The screen faces the teammate, so the person mostly sees its spill. Lines scroll while it types. */
export function createScreen(): { mesh: Mesh; scroll(dt: number, working: boolean): void } {
  const canvas = document.createElement("canvas");
  canvas.width = 128;
  canvas.height = 160;
  const g = canvas.getContext("2d")!;
  g.fillStyle = "#3f4478";
  g.fillRect(0, 0, 128, 160);
  const random = seeded(3);
  for (let i = 0; i < 17; i++) {
    g.fillStyle = ["#c9c4f2", "#e8c49a", "#9fd0b4", "#c9c4f2"][Math.floor(random() * 4)]!;
    g.fillRect(10 + Math.floor(random() * 3) * 9, 6 + i * 9.4, 20 + random() * 68, 3);
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.wrapT = RepeatWrapping;
  map.repeat.y = 0.55;
  const mesh = new Mesh(new PlaneGeometry(0.226, 0.122), new MeshBasicMaterial({ map }));
  const lean = 0.24;
  const c = Math.cos(LAPTOP.yaw);
  const s = Math.sin(LAPTOP.yaw);
  const up = 0.0725;
  const local = { y: 0.01 + up * Math.cos(lean), z: 0.07 + up * Math.sin(lean) - 0.0052 };
  mesh.position.set(LAPTOP.x + local.z * s, TABLE.y + local.y, LAPTOP.z + local.z * c);
  mesh.rotation.set(-lean, Math.PI + LAPTOP.yaw, 0, "YXZ");
  let step = 0;
  return {
    mesh,
    scroll(dt, working) {
      if (!working) return;
      step += dt;
      if (step < 0.28) return;
      step = 0;
      map.offset.y -= 9.4 / 160;
    },
  };
}

export function createSteam(time: { value: number }): Points {
  const count = 16;
  const seeds = new Float32Array(count * 3);
  for (let i = 0; i < count; i++) seeds.set([i / count, (i * 0.618) % 1, (i * 0.377) % 1], i * 3);
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(seeds, 3));
  const material = new ShaderMaterial({
    uniforms: { time, tint: { value: new Color(0xf6e3d2) } },
    transparent: true,
    depthWrite: false,
    vertexShader: /* glsl */ `
      uniform float time;
      varying float fade;
      void main() {
        float age = fract(position.x + time * 0.14);
        vec3 p = vec3(sin(age * 5.0 + position.y * 6.28 + time * 0.4) * 0.02 * age + (position.z - 0.5) * 0.02, age * 0.19, (position.y - 0.5) * 0.02);
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = (0.018 + age * 0.04) * projectionMatrix[1][1] * 500.0 / -view.z;
        fade = smoothstep(0.0, 0.25, age) * (1.0 - age);
      }`,
    fragmentShader: /* glsl */ `
      uniform vec3 tint;
      varying float fade;
      void main() {
        float a = smoothstep(0.5, 0.0, length(gl_PointCoord - 0.5));
        gl_FragColor = vec4(tint, a * fade * 0.14);
        #include <colorspace_fragment>
      }`,
  });
  const steam = new Points(geometry, material);
  steam.position.set(MUG.x, TABLE.y + 0.11, MUG.z);
  steam.frustumCulled = false;
  return steam;
}

/** Clock hands that show the real time; one draw, turned in the vertex shader. */
export function createClockHands(): { mesh: Mesh; update(): void } {
  const hands = [
    [0.009, CLOCK.radius * 0.5, 0x3f3444],
    [0.006, CLOCK.radius * 0.74, 0x3f3444],
    [0.0026, CLOCK.radius * 0.78, 0xc4574a],
  ] as const;
  const position: number[] = [];
  const which: number[] = [];
  const color: number[] = [];
  const index: number[] = [];
  const c = new Color();
  hands.forEach(([w, length, hex], i) => {
    c.setHex(hex);
    for (const [x, y] of [
      [-w / 2, -0.018],
      [w / 2, -0.018],
      [w * 0.3, length],
      [-w * 0.3, length],
    ] as const) {
      position.push(x, y, i * 0.0016);
      which.push(i);
      color.push(c.r, c.g, c.b);
    }
    index.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4, i * 4 + 2, i * 4 + 3);
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("which", new BufferAttribute(new Float32Array(which), 1));
  geometry.setAttribute("color", new BufferAttribute(new Float32Array(color), 3));
  geometry.setIndex(index);
  const angles = { value: [0, 0, 0] };
  const material = new ShaderMaterial({
    uniforms: { angles },
    vertexShader: /* glsl */ `
      attribute float which;
      attribute vec3 color;
      uniform float angles[3];
      varying vec3 tint;
      void main() {
        float a = angles[int(which + 0.5)];
        vec3 p = vec3(position.x * cos(a) + position.y * sin(a), position.y * cos(a) - position.x * sin(a), position.z);
        tint = color;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 tint;
      void main() {
        gl_FragColor = vec4(tint, 1.0);
        ${FINISH}
      }`,
  });
  const mesh = new Mesh(geometry, material);
  const [x, z] = onFarWall(CLOCK.u, FIREPLACE.depth + 0.048);
  mesh.position.set(x, CLOCK.y, z);
  mesh.rotation.y = FAR_YAW;
  const date = new Date();
  return {
    mesh,
    update() {
      date.setTime(Date.now());
      const seconds = date.getSeconds();
      const minutes = date.getMinutes() + seconds / 60;
      angles.value[0] = (((date.getHours() % 12) + minutes / 60) / 12) * Math.PI * 2;
      angles.value[1] = (minutes / 60) * Math.PI * 2;
      angles.value[2] = (seconds / 60) * Math.PI * 2;
    },
  };
}

/** Soft contact shade that travels with the stool: under its feet and on the cushion under the teammate. */
export type Blob = [x: number, y: number, z: number, rx: number, rz: number, strength: number];

export function stoolBlobs(): Blob[] {
  const spots: Blob[] = [
    [SEAT.x, 0.0185, SEAT.z, 0.3, 0.3, 0.42],
    [SEAT.x, SEAT_HEIGHT + 0.0035, SEAT.z + 0.015, 0.16, 0.12, 0.6],
  ];
  for (let i = 0; i < 3; i++) {
    const angle = -Math.PI / 2 + (i * Math.PI * 2) / 3;
    spots.push([
      SEAT.x + Math.cos(angle) * 0.17,
      0.019,
      SEAT.z + Math.sin(angle) * 0.17,
      0.06,
      0.06,
      0.6,
    ]);
  }
  return spots;
}

/** Soft contact shadows for things that are not in the bake. */
export function createBlobs(spots: Blob[]): Mesh {
  const position: number[] = [];
  const uv: number[] = [];
  const strength: number[] = [];
  const index: number[] = [];
  spots.forEach(([x, y, z, rx, rz, s], i) => {
    for (const [u, v] of [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ] as const) {
      position.push(x + u * rx, y, z - v * rz);
      uv.push(u, v);
      strength.push(s);
    }
    index.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4, i * 4 + 2, i * 4 + 3);
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("uv", new BufferAttribute(new Float32Array(uv), 2));
  geometry.setAttribute("strength", new BufferAttribute(new Float32Array(strength), 1));
  geometry.setIndex(index);
  const material = new ShaderMaterial({
    transparent: true,
    depthWrite: false,
    polygonOffset: true,
    polygonOffsetFactor: -2,
    vertexShader: /* glsl */ `
      attribute float strength;
      varying vec2 at;
      varying float dark;
      void main() { at = uv; dark = strength; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
    fragmentShader: /* glsl */ `
      varying vec2 at;
      varying float dark;
      void main() {
        float a = max(0.0, 1.0 - dot(at, at));
        gl_FragColor = vec4(0.008, 0.002, 0.008, a * a * dark);
      }`,
  });
  const mesh = new Mesh(geometry, material);
  mesh.renderOrder = 1;
  return mesh;
}
