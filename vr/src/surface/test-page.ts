/** Every element of the kit on a dim warm ground, and a self-check of touch, sinking and resizing. */
import * as THREE from "three";
import type { Hand, Touch, Touchable } from "../contracts";
import { codeSheet } from "../stage/media/code";
import shot from "../stage/scenes/after.png";
import {
  createBoard,
  createButton,
  createPicture,
  createTag,
  INK,
  input,
  loadFonts,
  SANS,
  SOFT,
  type Surface,
  scrolled,
  type Tone,
  TYPE,
  wrap,
} from ".";

declare global {
  interface Window {
    surfaceResult?: { calls: number; problems: string[] };
  }
}

const renderer = new THREE.WebGLRenderer({ antialias: true });
renderer.setSize(innerWidth, innerHeight);
document.body.append(renderer.domElement);
const scene = new THREE.Scene();
scene.background = new THREE.Color("#2a1d18");
const near = new URLSearchParams(location.search).get("view") === "near";
const camera = new THREE.PerspectiveCamera(near ? 44 : 50, innerWidth / innerHeight, 0.02, 10);
const eye = new THREE.Vector3(0, near ? 0 : -0.03, near ? 0.5 : 1);
camera.position.copy(eye);

const items: Touchable[] = [];
const touch: Touch = {
  add: (item) => (items.push(item), () => void items.splice(items.indexOf(item), 1)),
  update() {},
  raycaster: new THREE.Raycaster(),
  object: new THREE.Group(),
};

/** Puts a surface at (x, y) facing the eye. */
const place = (surface: Surface, x: number, y: number) => {
  surface.object.position.set(x, y, 0);
  surface.object.lookAt(eye);
  scene.add(surface.object);
};

await loadFonts("Оплата тормозит, потому что банк отвечает секунды Привет");

const sentence = createBoard({
  width: 340,
  height: 156,
  paint({ g, w, h }) {
    g.fillStyle = INK;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.font = `800 ${TYPE.heading * 1.1}px ${SANS}`;
    const rows = wrap(g, "Оплата тормозит, потому что банк отвечает 1,9 секунды.", w - 44);
    rows.forEach((row, i) => {
      g.fillText(row, w / 2, h / 2 + (i - (rows.length - 1) / 2) * 26);
    });
  },
});

const files = ["payment.ts", "bank-client.ts", "checkout.test.ts"];
let pressed = 0;
const notebook = createBoard({
  width: 270,
  height: 330,
  touch,
  paint({ g, w, pad, button }) {
    g.fillStyle = INK;
    g.font = `800 ${TYPE.heading}px ${SANS}`;
    g.fillText("Tests passed.", pad, pad + 14);
    g.fillStyle = SOFT;
    g.font = `600 ${TYPE.small}px ${SANS}`;
    g.fillText("Changed files", pad, pad + 34);
    files.forEach((file, i) => {
      const y = pad + 42 + i * 34;
      const down = button({
        id: file,
        x: pad,
        y,
        w: w - 2 * pad,
        h: 28,
        tone: "plum",
        press: () => pressed++,
      });
      g.fillStyle = INK;
      g.font = `800 ${TYPE.body}px ${SANS}`;
      g.fillText(file, pad + 10, y + 18 + (down ? 0.5 : 0));
    });
    scrolled(g, pad, pad + 149, w - 2 * pad, 51, 17, () => {
      g.fillStyle = INK;
      g.font = `600 ${TYPE.body}px ${SANS}`;
      const long =
        "I added a timeout: after 0.3 seconds we continue without waiting for the bank, and take the payment later. The customer sees the order at once.";
      wrap(g, long, w - 2 * pad).forEach((row, i) => {
        g.fillText(row, pad, pad + 162 + i * 17);
      });
    });
    input(g, {
      x: pad,
      y: pad + 212,
      w: w - 2 * pad,
      h: 26,
      text: "Run the tests again",
      caret: 8,
    });
    button({ id: "back", x: pad, y: pad + 248, w: 80, h: 30, tone: "plum", label: "Back" });
    button({
      id: "more",
      x: w - pad - 110,
      y: pad + 248,
      w: 110,
      h: 30,
      tone: "amber",
      label: "Show more",
    });
  },
});

const said = createTag({
  width: 300,
  height: 62,
  paint({ g, pad }) {
    g.fillStyle = SOFT;
    g.font = `600 ${TYPE.small}px ${SANS}`;
    g.fillText("You said", pad, 23);
    g.fillStyle = INK;
    g.font = `800 ${TYPE.strong + 1}px ${SANS}`;
    g.fillText("Почему оплата такая медленная?", pad, 44);
  },
});

const image = new Image();
image.src = shot;
await image.decode();
const picture = createPicture({ width: 250, image });
const code = await codeSheet({
  lines: [
    "const reply = await bank.confirm(order);",
    "const reply = await within(300, bank.confirm(order));",
    "if (!reply) return payLater(order);",
  ],
  language: "ts",
  highlight: [],
  removed: [1],
  added: [2, 3],
  width: 0,
});

const tones: [Tone, string, string?][] = [
  ["amber", "Send"],
  ["moss", "Allow", "Hold for one second"],
  ["coral", "Stop"],
  ["plum", "Back"],
];
const buttons = tones.map(([tone, label, note]) =>
  createButton({
    tone,
    label,
    ...(note ? { note } : {}),
    width: note ? 140 : 100,
    height: note ? 46 : 38,
    touch,
    onPress: () => pressed++,
  }),
);

if (near) place(sentence, 0, 0);
else {
  place(notebook, -0.43, 0);
  place(sentence, -0.03, 0.17);
  place(said, -0.03, -0.06);
  place(picture, 0.39, 0.1);
  place(code.surface, 0.14, -0.175);
  buttons.forEach((b, i) => {
    place(b.surface, [-0.21, -0.08, 0.05, 0.16][i]!, -0.3);
  });
  buttons[1]!.progress(0.55);
  buttons[2]!.press(1);
}
renderer.setAnimationLoop(() => renderer.render(scene, camera));

// Self-check: a finger on the first file row, then off; a standalone button; a resize.
const problems: string[] = [];
const hand = { haptic() {} } as unknown as Hand;
const press = (surface: Surface, x: number, y: number) => {
  const item = items.find((one) => one.object === surface.face)!;
  surface.object.updateMatrixWorld(true);
  const inner =
    surface === notebook
      ? { w: surface.width - 24, h: surface.height - 24 }
      : { w: surface.width, h: surface.height };
  item.press?.(
    hand,
    surface.face.localToWorld(
      new THREE.Vector3((x - inner.w / 2) / 1000, (inner.h / 2 - y) / 1000, 0.005),
    ),
  );
  item.release?.(hand);
};
press(notebook, 60, 14 + 56);
press(buttons[0]!.surface, 46, 18);
press(notebook, 4, 4);
if (pressed !== 2) problems.push(`${pressed} presses instead of 2`);
const before = (sentence.face.material as THREE.MeshBasicMaterial).map!.image as HTMLCanvasElement;
sentence.setSize(370, 156);
const after = (sentence.face.material as THREE.MeshBasicMaterial).map!.image as HTMLCanvasElement;
if (sentence.width !== 370 || before.width !== after.width) problems.push("resize did not redraw");
if (after.width < (370 - 24) * 3.2) problems.push("less than 3.2 pixels per millimetre");
sentence.setSize(340, 156);
requestAnimationFrame(() => {
  window.surfaceResult = { calls: renderer.info.render.calls, problems };
});
