/** Security and limits of the sandbox. The behaviour of plays is in cases-play.ts. */
import type * as THREE from "three";
import {
  accepted,
  type Case,
  drawn,
  expect,
  matchesError,
  mesh,
  rayAt,
  refused,
  sleep,
} from "./case-kit";
import { PLAY_CASES } from "./cases-play";
import { stageStats } from "./host";
import { LIMITS } from "./protocol";
import { openFrame } from "./sandbox";
import { createValidator } from "./validate";

export type { Case };

const triangle = (body: string) => `const g = new THREE.BufferGeometry();
g.setAttribute("position", new THREE.Float32BufferAttribute([0,0,0, 0.1,0,0, 0,0.1,0], 3));
${body}
scene.add(new THREE.Mesh(g, new THREE.MeshStandardMaterial()));`;

const probeWorker = `onmessage = async ({ data: { port } }) => {
  const open = [];
  const attempt = async (name, fn) => { try { await fn(); open.push(name); } catch {} };
  await attempt("fetch", () => fetch("https://example.test/fetch"));
  await attempt("WebSocket", () => new Promise((ok, no) => { const s = new WebSocket("wss://example.test/ws"); s.onopen = ok; s.onerror = no; }));
  await attempt("importScripts", () => importScripts("https://example.test/a.js"));
  await attempt("import()", () => import("https://example.test/b.js"));
  await attempt("indexedDB", () => new Promise((ok, no) => { const r = indexedDB.open("x"); r.onsuccess = ok; r.onerror = no; }));
  await attempt("caches", () => caches.open("x"));
  await attempt("eval", () => eval("1"));
  port.postMessage({ open, origin: self.origin });
};`;

const SANDBOX_CASES: Case[] = [
  refused("loop", "infinite loop", "for (;;) {}", "infinite loop or too much work in top level"),
  refused(
    "loop-after-await",
    "infinite loop after await",
    "await wait(0.1);\nfor (;;) {}",
    "infinite loop or too much work in the play",
  ),
  refused(
    "jobs-loop",
    "endless chain of promises",
    "for (;;) await null;",
    "infinite loop or too much work",
  ),
  refused(
    "loop-frame",
    "infinite loop inside onFrame",
    "onFrame(() => {\n  for (;;) {}\n});",
    "infinite loop or too much work in the first onFrame",
  ),
  refused(
    "watchdog",
    "stuck inside a builtin (watchdog)",
    "Array.prototype.indexOf.call({ length: 2 ** 52 }, 1);",
    "no answer for 1000 ms in top level",
  ),
  refused(
    "memory",
    "memory bomb: objects",
    "const a = [];\nfor (;;) a.push(new Array(1e5).fill({}));",
    "memory limit of 96 MB",
  ),
  refused(
    "memory-small",
    "memory bomb: small objects",
    "const a = [];\nfor (;;) a.push({ x: [1, 2, 3] });",
    "memory limit of 96 MB",
    "crashed",
    "too much work",
  ),
  refused(
    "memory-typed",
    "memory bomb: typed arrays",
    "const a = [];\nfor (;;) a.push(new Float64Array(1e6));",
    "memory limit of 96 MB",
  ),
  refused("fetch", "fetch", 'fetch("https://example.test/x");', "'fetch' is not defined"),
  refused(
    "websocket",
    "WebSocket",
    'new WebSocket("wss://example.test/x");',
    "'WebSocket' is not defined",
  ),
  refused(
    "importscripts",
    "importScripts",
    'importScripts("https://example.test/x.js");',
    "'importScripts' is not defined",
  ),
  refused(
    "import",
    "dynamic import",
    'await import("https://example.test/x.js");',
    'is not allowed; only "three"',
  ),
  refused("indexeddb", "indexedDB", 'indexedDB.open("x");', "'indexedDB' is not defined"),
  refused("caches", "caches", 'await caches.open("x");', "'caches' is not defined"),
  refused(
    "postmessage",
    "postMessage to the parent",
    'const f = (() => {}).constructor("return this")();\nif (f.postMessage || f.parent || f.self || f.fetch) throw new Error("host reachable");\nparent.postMessage({ type: "frame" }, "*");',
    "'parent' is not defined",
  ),
  refused(
    "forged",
    "forged scene message",
    'JSON.stringify = () => \'{"nodes":[{"id":1,"kind":"mesh","matrix":[1],"geometry":{"position":99},"material":{}}],"removed":[],"errors":[],"says":[]}\';',
    "bad position buffer",
    "transform contains",
    "incomplete object",
  ),
  {
    id: "validator",
    name: "host rejects forged messages",
    async run() {
      const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
      const material = {
        color: [1, 1, 1],
        emissive: [0, 0, 0],
        opacity: 1,
        roughness: 1,
        metalness: 0,
        side: 0,
        vertexColors: false,
        size: 0.01,
        wireframe: false,
      };
      const state = { top: 1, step: 0, managed: false, turned: false };
      const node = {
        id: 1,
        kind: "mesh",
        state,
        matrix: identity,
        geometry: { position: 0, index: 1 },
        material,
      };
      const text = {
        id: 2,
        kind: "text",
        state,
        matrix: identity,
        spec: { text: "x", size: 0.02, color: 0, width: 0, weight: 600, sentence: false },
      };
      const picture = {
        id: 3,
        kind: "picture",
        state,
        matrix: identity,
        spec: { name: "a", width: 0, crop: [0, 0, 1, 1] },
      };
      const good = [new Float32Array(9).buffer, new Uint32Array([0, 1, 2]).buffer];
      const send = (nodes: object[], buffers: unknown = good, says: unknown = []) =>
        createValidator(LIMITS, new Set(["a"]))(
          JSON.stringify({ nodes, removed: [], errors: [], says }),
          buffers,
        );
      const patched = (patch: object, buffers?: unknown) => send([{ ...node, ...patch }], buffers);
      send([node, text, picture], good, [[1, "hi"]]);
      const forged: [string, () => unknown][] = [
        ["shader type", () => patched({ kind: "shader" })],
        ["NaN transform", () => patched({ matrix: [NaN, ...identity.slice(1)] })],
        ["huge index", () => patched({}, [good[0], new Uint32Array([0, 1, 4e9]).buffer])],
        ["negative buffer ref", () => patched({ geometry: { position: -1 } })],
        ["negative id", () => patched({ id: -5 })],
        ["misaligned buffer", () => patched({}, [new ArrayBuffer(7), good[1]])],
        ["oversized", () => patched({}, [new ArrayBuffer(3 * 1024 * 1024), good[1]])],
        ["string colour", () => patched({ material: { ...material, color: "red" } })],
        ["not buffers", () => patched({}, [{ byteLength: 0 }])],
        ["no state", () => patched({ state: undefined })],
        ["huge step", () => patched({ state: { ...state, step: 1e9 } })],
        ["huge text", () => send([{ ...text, spec: { ...text.spec, text: "x".repeat(5000) } }])],
        ["huge letters", () => send([{ ...text, spec: { ...text.spec, size: 3 } }])],
        [
          "unknown picture",
          () =>
            send([{ ...picture, spec: { ...picture.spec, name: "https://example.test/x.png" } }]),
        ],
        [
          "crop outside",
          () => send([{ ...picture, spec: { ...picture.spec, crop: [0, 0, 9, 9] } }]),
        ],
        [
          "lift of nothing",
          () => send([{ id: 4, kind: "lift", state, matrix: identity, spec: { of: 99, line: 1 } }]),
        ],
        ["sheet with geometry", () => send([{ ...text, geometry: node.geometry }])],
        [
          "too many sheets",
          () => send(Array.from({ length: 25 }, (_, i) => ({ ...text, id: i + 10 }))),
        ],
        ["long sentence", () => send([], [], [[1, "x".repeat(500)]])],
        [
          "many sentences",
          () =>
            send(
              [],
              [],
              Array.from({ length: 20 }, (_, i) => [i, "x"]),
            ),
        ],
      ];
      for (const [name, attempt] of forged) {
        let passed = true;
        try {
          attempt();
        } catch {
          passed = false;
        }
        expect(!passed, `${name} accepted`);
      }
      return `${forged.length} forged messages rejected`;
    },
  },
  {
    id: "csp",
    name: "iframe CSP and opaque origin (raw worker)",
    async run() {
      const frame = openFrame(probeWorker, {});
      const report = await new Promise<{ open: string[]; origin: string }>((done, no) => {
        frame.port.onmessage = (event) => done(event.data);
        setTimeout(() => no(new Error("probe did not answer")), 5000);
      });
      frame.element.remove();
      expect(report.origin === "null", `origin ${report.origin}`);
      expect(report.open.length === 0, `open: ${report.open.join(", ")}`);
      return "fetch, WebSocket, importScripts, import(), indexedDB, caches, eval all blocked; origin null";
    },
  },
  refused(
    "nan",
    "malformed: NaN position",
    triangle("g.attributes.position.setX(1, NaN);"),
    "position contains NaN",
  ),
  refused(
    "index",
    "malformed: huge index",
    triangle("g.setIndex([0, 1, 4000000000]);"),
    "index 4000000000 is outside the 3 vertices",
  ),
  refused(
    "negative-range",
    "malformed: negative draw range",
    triangle("g.setDrawRange(0, -3);"),
    "drawRange must not be negative",
  ),
  refused(
    "negative-count",
    "malformed: negative instance count",
    "const m = new THREE.InstancedMesh(new THREE.BoxGeometry(), new THREE.MeshStandardMaterial(), 4);\nm.count = -5;\nscene.add(m);",
    "instance count -5",
  ),
  refused(
    "triangles",
    "200k triangles",
    "scene.add(new THREE.Mesh(new THREE.PlaneGeometry(0.5, 0.5, 500, 200), new THREE.MeshStandardMaterial()));",
    "too many triangles: 200000, limit 60000",
  ),
  refused(
    "draws",
    "61 meshes",
    "const g = new THREE.BoxGeometry(0.01, 0.01, 0.01);\nfor (let i = 0; i < 61; i++) scene.add(new THREE.Mesh(g, new THREE.MeshStandardMaterial()));",
    "too many drawn objects: 61",
  ),
  refused(
    "sheets",
    "25 texts",
    'for (let i = 0; i < 25; i++) scene.add(text("x"));',
    "too many texts, code sheets and pictures: 25",
  ),
  refused(
    "shader",
    "custom shader",
    "scene.add(new THREE.Mesh(new THREE.BoxGeometry(), new THREE.ShaderMaterial()));",
    "custom shaders are not supported",
  ),
  refused(
    "texture",
    "texture",
    "scene.add(new THREE.Mesh(new THREE.BoxGeometry(), new THREE.MeshStandardMaterial({ map: new THREE.Texture() })));",
    "textures are not supported",
  ),
  refused("syntax", "syntax error on line 3", "const a = 1;\nconst b = 2;\nconst c = ;", [
    "SyntaxError",
    "(line 3)",
  ]),
  refused("runtime", "runtime error on line 3", "const a = 1;\nconst b = null;\nb.x = a;", [
    "TypeError",
    "(line 3)",
  ]),
  refused(
    "await-error",
    "error after await keeps its line",
    "await wait(0.1);\nconst b = null;\nb.x = 1;",
    ["TypeError", "(line 3)"],
  ),
  refused(
    "async-error",
    "rejection from an awaited function",
    "const f = async () => {\n  await wait(0.1);\n  throw new Error('broken');\n};\nawait f();",
    "Error: broken (line 3)",
  ),
  refused(
    "frame-error",
    "error thrown inside onFrame",
    "onFrame(() => {\n  const a = undefined;\n  a.x;\n});",
    ["onFrame: TypeError", "(line 3)"],
  ),
  {
    id: "late-error",
    name: "onSelect error keeps the scene",
    async run(context) {
      await accepted(context, `${mesh}m.userData.onSelect = () => {\n  null.x;\n};`);
      await sleep(600);
      context.errors.length = 0;
      context.stage.touch(rayAt(drawn(context)[0]!));
      await sleep(500);
      expect(
        matchesError(context.errors[0] ?? "", ["onSelect", "(line 3)"]),
        `onError: ${context.errors[0]}`,
      );
      expect(drawn(context).length === 1, "scene was cleared");
      return context.errors[0]!;
    },
  },
  {
    id: "late-hang",
    name: "later hang clears the scene",
    async run(context) {
      await accepted(context, `${mesh}m.userData.onSelect = () => { for (;;) {} };`);
      await sleep(600);
      context.errors.length = 0;
      context.stage.touch(rayAt(drawn(context)[0]!));
      await sleep(1900);
      expect(
        matchesError(context.errors[0] ?? "", "infinite loop", "no answer"),
        `onError: ${context.errors[0]}`,
      );
      expect(drawn(context).length === 0, "scene stayed");
      return context.errors[0]!;
    },
  },
  {
    id: "large-heap",
    name: "keeps updating past 16 MB of memory",
    async run(context) {
      context.errors.length = 0;
      await accepted(
        context,
        `const keep = new Float32Array(6e6);
const line = new THREE.Line(new THREE.BufferGeometry(), new THREE.LineBasicMaterial());
scene.add(line);
onFrame((t) => line.geometry.setFromPoints([new THREE.Vector3(), new THREE.Vector3(0.1, Math.sin(t) * 0.1 + keep[0], 0)]));`,
      );
      const tip = () => (drawn(context)[0] as THREE.Mesh).geometry.getAttribute("position").getY(1);
      await sleep(200);
      const first = tip();
      await sleep(400);
      expect(
        context.errors.length === 0 && tip() !== first,
        `stopped: ${context.errors[0] ?? "no change"}`,
      );
      return "still updating, no errors";
    },
  },
  {
    id: "slow",
    name: "slow onFrame lowers the update rate",
    async run(context) {
      await accepted(
        context,
        `${mesh}onFrame((t) => { let x = 0; for (let i = 0; i < 4e5; i++) x += i; m.rotation.y = t; });`,
      );
      await sleep(3000);
      expect(stageStats.rateLevel > 0, `level 0 at ${stageStats.workerMs.toFixed(1)} ms`);
      const seen = new Set<number>();
      for (let i = 0; i < 20; i++) {
        seen.add(drawn(context)[0]!.matrix.elements[0]!);
        await sleep(16);
      }
      expect(seen.size > 6, `only ${seen.size} poses in 20 frames, no interpolation`);
      return `${stageStats.workerMs.toFixed(1)} ms per update, rate level ${stageStats.rateLevel}, ${seen.size} poses in 20 samples`;
    },
  },
];

/** A ray from in front of an object straight into it. */

export const CASES: Case[] = [...PLAY_CASES, ...SANDBOX_CASES];
