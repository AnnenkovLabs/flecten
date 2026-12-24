import {
  BackSide,
  Group,
  Mesh,
  MeshBasicMaterial,
  Plane,
  PlaneGeometry,
  SphereGeometry,
  SRGBColorSpace,
  Vector3,
  VideoTexture,
} from "three";
import type { Frame, Hand, Touch } from "../contracts";
import { createViewer } from "../share/viewer";
import {
  createSurface,
  FRAME,
  felt,
  frameGeometry,
  INK,
  releaseFrame,
  SANS,
  SOFT,
  woodMaterial,
  wrap,
} from "../surface";
import { t } from "../text";
import { matte } from "./materials";
import { face } from "./place";
import { tap } from "./sound";

/** Width, position and turn of the three places, relative to the table top. */
const PLACES = {
  Small: { width: 0.52, at: [-0.54, 0.51, -0.34], yaw: 0.45 },
  Large: { width: 1.25, at: [0, 0.74, -0.95], yaw: 0 },
  Cinema: { width: 2.2, at: [0, 1.0, -1.35], yaw: 0 },
} as const;
type Place = keyof typeof PLACES;

export interface Screen {
  object: Group;
  toggle(): void;
  /** Ends the cinema dimming; the place and size stay. */
  lightsOn(): void;
  update(frame: Frame): void;
}

/** A walnut frame that shows a window of the computer. Grab the frame to resize it. */
export function createScreen(touch: Touch): Screen {
  const object = new Group();
  const frame = new Group();
  const video = document.createElement("video");
  video.playsInline = true;
  let texture: VideoTexture | undefined;
  let aspect = 16 / 9;
  let width: number = PLACES.Small.width;
  let unreachable = false;
  let grip: Hand | undefined;
  let gripFrom = 1;
  let widthFrom = width;
  let viewer: { close(): void } | undefined;
  const plane = new Plane();
  const normal = new Vector3();
  const center = new Vector3();
  const origin = new Vector3();
  const direction = new Vector3();

  const surface = new MeshBasicMaterial({ color: 0xffffff, toneMapped: false, transparent: true });
  const picture = new Mesh(new PlaneGeometry(1, 1), surface);
  const waiting = createSurface({
    width: 320,
    height: 180,
    look: "plain",
    paint({ g, w, h }) {
      felt(g, w, h, true);
      g.textAlign = "center";
      g.fillStyle = SOFT;
      g.font = `600 14px ${SANS}`;
      g.fillText(t("Computer screen"), w / 2, 36);
      g.fillStyle = INK;
      g.font = `800 17px ${SANS}`;
      const text = unreachable
        ? t("This headset and your computer are not on the same network.")
        : t("On your computer open {address} and press Share.", {
            address: `\n${location.host}/vr/share.html\n`,
          });
      wrap(g, text, w - 44).forEach((line, i) => {
        g.fillText(line, w / 2, 76 + i * 24);
      });
    },
  });
  // Drawn with the transparent things, so the cinema dimming stays behind it.
  const walnut = woodMaterial().clone();
  walnut.transparent = true;
  const rim = new Mesh(undefined, walnut);
  const corner = new Mesh(new SphereGeometry(0.022, 16, 12), matte(0xd9a44e, 0.8).clone());
  corner.material.transparent = true;
  let current: Place = "Small";
  const places = createSurface({
    width: 262,
    height: 40,
    look: "bare",
    touch,
    tap: () => tap("paper", 0.6),
    paint({ button }) {
      (Object.keys(PLACES) as Place[]).forEach((name, i) => {
        button({
          id: name,
          x: 2 + i * 88,
          y: 3,
          w: 82,
          h: 34,
          tone: name === current ? "amber" : "plum",
          label: t(name),
          press: () => move(name),
        });
      });
    },
  });

  const dim = new Mesh(
    new SphereGeometry(1.7, 32, 20),
    new MeshBasicMaterial({
      color: 0x07060a,
      transparent: true,
      opacity: 0.72,
      side: BackSide,
      depthWrite: false,
      depthTest: false,
    }),
  );
  // Cinema darkens everything drawn before it; the screen is drawn after it.
  dim.renderOrder = 10;
  dim.visible = false;

  function shape(): void {
    const w = width;
    const h = width / aspect;
    // The same walnut frame as every board, grown with the picture so a large one is not hair thin.
    const scale = Math.max(1, w / 0.6);
    const edge = (FRAME / 1000) * scale;
    releaseFrame(rim.geometry);
    rim.geometry = frameGeometry((w * 1000) / scale + 2 * FRAME, (h * 1000) / scale + 2 * FRAME);
    rim.scale.setScalar(scale);
    picture.scale.set(w, h, 1);
    waiting.object.scale.set(w / 0.32, h / 0.18, 1);
    corner.position.set(w / 2 + edge / 2, -h / 2 - edge / 2, 0.02);
  }

  function move(name: Place): void {
    const place = PLACES[name];
    current = name;
    places.redraw();
    width = place.width;
    frame.position.fromArray(place.at);
    frame.rotation.set(0, place.yaw, 0);
    dim.visible = name === "Cinema";
    shape();
  }

  // The rim is the handle.
  frame.add(rim, picture, waiting.object, corner);
  frame.traverse((part) => (part.renderOrder = 11));
  // The sizes stay within reach, over the tags, wherever the picture stands.
  face(places.object, -0.4, 0.222, 0.265);
  places.object.rotation.order = "YXZ";
  places.object.rotation.x = -0.35;
  places.object.traverse((part) => (part.renderOrder = 11));
  for (const surface of [waiting, places])
    (surface.face.material as MeshBasicMaterial).transparent = true;
  picture.position.z = 0.002;
  picture.visible = false;
  object.add(frame, dim, places.object);
  object.visible = false;
  move("Small");
  /** How far from the screen's centre the hand points, on the screen's own plane. */
  function reach(hand: Hand): number {
    origin.setFromMatrixPosition(hand.ray);
    direction.set(0, 0, -1).transformDirection(hand.ray);
    frame.getWorldPosition(center);
    normal.set(0, 0, 1).transformDirection(frame.matrixWorld);
    plane.setFromNormalAndCoplanarPoint(normal, center);
    const along = plane.distanceToPoint(origin) / -normal.dot(direction);
    return Number.isFinite(along) && along > 0
      ? origin.addScaledVector(direction, along).distanceTo(center)
      : hand.tip.distanceTo(center);
  }

  touch.add({
    object: corner,
    press(hand) {
      grip = hand;
      gripFrom = Math.max(0.05, reach(hand));
      widthFrom = width;
    },
    release: () => (grip = undefined),
  });

  function show(stream: MediaStream | undefined): void {
    // Video and sound arrive as two tracks of one stream; the second one must not restart it.
    if (stream && video.srcObject === stream) return;
    video.srcObject = stream ?? null;
    picture.visible = stream !== undefined;
    waiting.object.visible = !picture.visible;
    if (!stream) return;
    unreachable = false;
    object.visible = true;
    // A browser that refuses sound before a first touch starts it on the next one.
    void video
      .play()
      .catch(() => addEventListener("pointerdown", () => void video.play(), { once: true }));
    texture ??= new VideoTexture(video);
    texture.colorSpace = SRGBColorSpace;
    surface.map = texture;
    surface.needsUpdate = true;
  }

  video.addEventListener("resize", () => {
    if (!video.videoHeight) return;
    aspect = video.videoWidth / video.videoHeight;
    shape();
  });

  return {
    object,
    lightsOn: () => (dim.visible = false),
    toggle() {
      object.visible = !object.visible;
      // Listening starts the first time the person asks for the screen.
      viewer ??= createViewer(show, () => {
        unreachable = true;
        show(undefined);
        waiting.redraw();
      });
    },
    update() {
      if (!grip) return;
      const next = Math.min(2.6, Math.max(0.35, widthFrom * (reach(grip) / gripFrom)));
      if (Math.abs(next - width) < 0.01) return;
      width = next;
      shape();
    },
  };
}
