import * as THREE from "three";

type Shot = { object: THREE.Mesh | THREE.Line | THREE.Points; matrix: THREE.Matrix4 }[];
const KEPT = 40;

/** Remembers how the play looked over time, and renders four of those moments from the person's eye. */
export function createPoster() {
  let shots: Shot[] = [];
  let every = 400;
  let last = -Infinity;

  return {
    /** The first shot waits until the first sheet has grown. */
    reset(now: number) {
      shots = [];
      every = 400;
      last = now + 600 - every;
    },
    record(root: THREE.Object3D, now: number, force = false) {
      if (!force && now - last < every) return;
      last = now;
      root.updateMatrixWorld();
      const inverse = new THREE.Matrix4().copy(root.matrixWorld).invert();
      const shot: Shot = [];
      root.traverseVisible((o) => {
        const mesh = o as THREE.Mesh;
        if (!mesh.geometry || !mesh.material) return;
        const copy = mesh.clone(false) as THREE.Mesh;
        copy.material = (mesh.material as THREE.Material).clone();
        // The shadow quads are rewritten in place, so their state has to be copied.
        if ((mesh.material as THREE.MeshBasicMaterial).vertexColors)
          copy.geometry = mesh.geometry.clone();
        shot.push({
          object: copy,
          matrix: new THREE.Matrix4().multiplyMatrices(inverse, mesh.matrixWorld),
        });
      });
      shots.push(shot);
      if (shots.length > KEPT) {
        shots = shots.filter((_, i) => i % 2 === 1);
        every *= 2;
      }
    },
    /** Four PNG data URLs, first to last; `eye` is relative to the anchor. */
    render(eye: THREE.Vector3): string[] {
      if (!shots.length) return [];
      const renderer = new THREE.WebGLRenderer({ antialias: true });
      renderer.setSize(960, 540, false);
      const camera = new THREE.PerspectiveCamera(52, 16 / 9, 0.05, 10);
      camera.position.copy(eye);
      camera.lookAt(0, 0.23, 0);
      const stage = new THREE.Scene();
      stage.background = new THREE.Color(0x26232c);
      const sun = new THREE.DirectionalLight(0xfff1df, 1.6);
      sun.position.set(0.5, 1.5, 0.8);
      const table = new THREE.Mesh(
        new THREE.BoxGeometry(1.5, 0.04, 0.85),
        new THREE.MeshLambertMaterial({ color: 0xa8703f }),
      );
      table.position.y = -0.021;
      stage.add(new THREE.HemisphereLight(0xf4ecdf, 0x3a3344, 1.5), sun, table);
      const content = new THREE.Group();
      stage.add(content);
      const urls = [0, 1, 2, 3].map((i) => {
        content.clear();
        for (const { object, matrix } of shots[Math.round((i / 3) * (shots.length - 1))]!) {
          object.matrixAutoUpdate = false;
          object.matrix.copy(matrix);
          object.matrixWorldAutoUpdate = true;
          content.add(object);
        }
        renderer.render(stage, camera);
        return renderer.domElement.toDataURL("image/png");
      });
      table.geometry.dispose();
      table.material.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      return urls;
    },
  };
}
