import * as THREE from "three";
import type { Context } from "./test-page";

export interface Case {
  id: string;
  name: string;
  run(context: Context): Promise<string>;
}

export const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
export function expect(condition: unknown, problem: string): asserts condition {
  if (!condition) throw new Error(problem);
}

/** Every mesh and sheet of the stage that is on the table. */
export const drawn = (context: Context) => {
  const found: THREE.Object3D[] = [];
  context.anchor.traverse((o) => void (o.userData.stageId !== undefined && found.push(o)));
  return found;
};

export const mesh =
  "const m = new THREE.Mesh(new THREE.BoxGeometry(0.1,0.1,0.1), new THREE.MeshStandardMaterial()); m.position.y = 0.05; scene.add(m);\n";

type ErrorText = string | readonly string[];

export function matchesError(error: string, ...alternatives: ErrorText[]): boolean {
  const text = error.toLowerCase();
  return alternatives.some((expected) =>
    (typeof expected === "string" ? [expected] : expected).every((part) =>
      text.includes(part.toLowerCase()),
    ),
  );
}

/** The play must fail with the expected error within 4000 ms, leaving nothing on the table. */
export const refused = (
  id: string,
  name: string,
  code: string,
  ...expected: ErrorText[]
): Case => ({
  id,
  name,
  async run(context) {
    context.stage.clear();
    const began = performance.now();
    const result = await context.run(code);
    const took = performance.now() - began;
    expect(!result.ok, "accepted");
    expect(matchesError(result.error, ...expected), `wrong error: ${result.error}`);
    expect(took < 4000, `took ${Math.round(took)} ms`);
    expect(drawn(context).length === 0, "something stayed on the table");
    return `${result.error} (${Math.round(took)} ms)`;
  },
});

export const accepted = async (context: Context, code: string): Promise<void> => {
  const result = await context.run(code);
  expect(result.ok, `refused: ${"error" in result ? result.error : ""}`);
};

export function rayAt(object: THREE.Object3D): THREE.Raycaster {
  object.updateWorldMatrix(true, false);
  const target = object.getWorldPosition(new THREE.Vector3());
  const eye = target.clone().add(new THREE.Vector3(0, 0, 1));
  return new THREE.Raycaster(eye, new THREE.Vector3(0, 0, -1));
}
