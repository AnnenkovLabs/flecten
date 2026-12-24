import {
  type BufferGeometry,
  DirectionalLight,
  Group,
  HemisphereLight,
  type Material,
  Mesh,
  PCFShadowMap,
  ShadowMaterial,
  SpotLight,
} from "three";
import { surface } from "./geometry";
import { FIRE, LAMP, RUG, TABLE } from "./layout";

/** A flat superellipse that only shows shadows. */
function catcher(
  halfW: number,
  halfD: number,
  power: number,
  opacity: number,
): Mesh<BufferGeometry, ShadowMaterial> {
  const radii = [0, 0.5, 1];
  const angles = Array.from({ length: 49 }, (_, i) => (i / 48) * Math.PI * 2);
  const curve = (c: number): number => Math.sign(c) * Math.abs(c) ** (2 / power);
  const geometry = surface(angles, radii, (a, r, position, normal) => {
    position.set(curve(Math.cos(a)) * halfW * r, 0, -curve(Math.sin(a)) * halfD * r);
    normal.set(0, 1, 0);
  });
  const mesh = new Mesh(
    geometry,
    new ShadowMaterial({
      color: 0x1c0a14,
      opacity,
      depthWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: -2,
    }),
  );
  mesh.receiveShadow = true;
  // The host owns the renderer; shadows switch themselves on the first time a catcher is drawn.
  mesh.onBeforeRender = (renderer) => {
    if (renderer.shadowMap.enabled) return;
    renderer.shadowMap.enabled = true;
    renderer.shadowMap.type = PCFShadowMap;
    (mesh.material as Material).needsUpdate = true;
  };
  return mesh;
}

export interface Lights {
  group: Group;
  /** Travels with the table. */
  tableShadow: Mesh;
  /** `lamp` breathes while the teammate thinks, `fire` flickers. */
  set(lamp: number, fire: number): void;
  invalidate(): void;
}

/** Real lights only touch moving things: hands, cards, scenes and games. The room itself is baked. */
export function createLights(): Lights {
  const group = new Group();
  const lamp = new SpotLight(0xffb570, 2.6, 6, 1.05, 0.8, 1.2);
  lamp.position.set(LAMP.x, LAMP.y - 0.08, LAMP.z);
  lamp.target.position.set(TABLE.x, 0, TABLE.z - 0.1);
  lamp.castShadow = true;
  lamp.shadow.mapSize.set(1024, 1024);
  lamp.shadow.camera.near = 0.25;
  lamp.shadow.camera.far = 2.6;
  lamp.shadow.radius = 6;
  lamp.shadow.bias = -0.0015;
  const moon = new DirectionalLight(0x8d98ff, 0.55);
  moon.position.set(0.8, 1.9, -3);
  // From the person's side: the lamp hangs above, so faces turned to them would go black.
  const front = new DirectionalLight(0xffd9bd, 1.1);
  front.position.set(0.4, 1.3, 2);
  const hearth = new DirectionalLight(0xff8a3a, 0.6);
  hearth.position.set(FIRE.x, FIRE.y + 0.5, FIRE.z);
  group.add(lamp, lamp.target, moon, front, hearth, new HemisphereLight(0xd9b8c8, 0x3a2418, 0.75));

  const tableShadow = catcher(TABLE.halfW - 0.035, TABLE.halfD - 0.035, 2.7, 0.4);
  tableShadow.position.set(TABLE.x, TABLE.y + 0.0012, TABLE.z);
  const rugShadow = catcher(RUG.radius, RUG.radius, 2, 0.34);
  rugShadow.position.set(RUG.x, 0.017, RUG.z);
  group.add(rugShadow);
  return {
    group,
    tableShadow,
    set(breath, fire) {
      lamp.intensity = 2.6 * breath;
      hearth.intensity = 0.6 * fire * fire;
    },
    invalidate() {
      lamp.shadow.needsUpdate = true;
    },
  };
}
