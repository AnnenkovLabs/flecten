import { Group, Mesh, MeshStandardMaterial, SphereGeometry, Vector3 } from "three";

/** A stand-in teammate with its back to the person: a plush blob on the table and two springy cushions. */
export function createTarget() {
  const group = new Group();
  const wool = new MeshStandardMaterial({ color: 0xf0b21c, roughness: 0.95 });
  const ball = (x: number, y: number, z: number, r: number): Mesh => {
    const mesh = new Mesh(new SphereGeometry(r, 32, 24), wool);
    mesh.position.set(x, y, z);
    group.add(mesh);
    return mesh;
  };
  ball(0, 0.93, -0.92, 0.095);
  ball(0, 1.045, -0.91, 0.06);
  for (const side of [-1, 1]) ball(side * 0.06, 0.76, -0.91, 0.042);
  const homes = [new Vector3(-0.055, 0.83, -0.85), new Vector3(0.055, 0.83, -0.85)];
  const cushions = homes.map((home) => ({
    center: home.clone(),
    radius: 0.062,
    speed: new Vector3(),
    mesh: ball(home.x, home.y, home.z, 0.062),
  }));
  const away = new Vector3();
  const log: Array<{ speed: number; side: number }> = [];
  const root = new Group();
  root.position.set(0, 0.72, -0.91);
  return {
    group,
    root,
    cushions,
    log,
    turnBack(_on: boolean) {},
    swat(at: Vector3, velocity: Vector3): boolean {
      let landed = false;
      cushions.forEach((cushion, side) => {
        if (at.distanceTo(cushion.center) > 0.12) return;
        cushion.speed.addScaledVector(velocity, 0.085);
        cushion.speed.clampLength(0, 1.1);
        log.push({ speed: velocity.length(), side });
        landed = true;
      });
      return landed;
    },
    update(dt: number) {
      cushions.forEach((cushion, i) => {
        away.subVectors(cushion.center, homes[i]!);
        cushion.speed.addScaledVector(away, -520 * dt).multiplyScalar(Math.exp(-dt * 6.5));
        cushion.center.addScaledVector(cushion.speed, dt);
        cushion.mesh.position.copy(cushion.center);
      });
    },
  };
}
