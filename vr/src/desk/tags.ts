import { CylinderGeometry, Group, Mesh } from "three";
import { DIFFICULTY_NAMES } from "../../../shared/difficulty";
import type { VrAgent } from "../client/types";
import type { Touch } from "../contracts";
import { AMBER, createSurface, fit, GRAPHITE, INK, SANS } from "../surface";
import { t } from "../text";
import { contactShadow, matte, plank } from "./materials";
import type { MenuKind } from "./menu";
import { levelName } from "./names";
import { tap } from "./sound";

/** Column, lower edge, height and width of each tag above the table, metres. */
const HANG = {
  new: [0, 0.151, 0.035, 0.322],
  project: [-0.082, 0.103, 0.042, 0.158],
  chat: [0.082, 0.103, 0.042, 0.158],
  model: [-0.082, 0.055, 0.042, 0.158],
  settings: [0.082, 0.055, 0.042, 0.158],
  // The longer words get the wider tag.
  screen: [-0.061, 0.015, 0.034, 0.2],
  exercise: [0.103, 0.015, 0.034, 0.116],
} as const;
type Place = keyof typeof HANG;
/** Low on purpose: seen from the chair it must not rise in front of the fire. */
const RAIL = 0.195;
const CORD = Number.parseInt(AMBER.slice(1), 16);

export interface TagHost {
  showScreen(): void;
  newChat(): void;
  open(kind: MenuKind): void;
}

export interface Tags {
  object: Group;
  /** The title of the open chat, as far as it is known. */
  title(): string;
  named(id: string, title: string): void;
  refresh(): Promise<void>;
}

/** A low walnut stand with hanging wool tags: a new chat, the project and chat, the model and settings. */
export function createTags(touch: Touch, agent: VrAgent, host: TagHost): Tags {
  const object = new Group();
  const titles = new Map<string, string>();
  const title = () => titles.get(agent.current().chat) ?? t("New chat");

  type Words = [small: string, large: string, detail?: string];
  function tag(place: Place, press: () => void, text: () => Words) {
    const [x, bottom, height, width] = HANG[place];
    const tone = place === "new" ? "amber" : "plum";
    const surface = createSurface({
      width: width * 1000,
      height: height * 1000,
      look: "bare",
      touch,
      tap: () => tap("wood", 0.5),
      paint({ g, w, h, button }) {
        const down = button({ id: place, x: 0, y: 0, w, h, tone, press });
        let [small, large, detail] = text();
        g.font = `800 16px ${SANS}`;
        if (detail) {
          if (g.measureText(`${large} · ${detail}`).width <= w - 14) large = `${large} · ${detail}`;
          else small = `${small} · ${detail}`;
        }
        g.fillStyle = tone === "amber" ? GRAPHITE : INK;
        g.textAlign = "center";
        const sink = down ? 0.6 : 0;
        if (small) {
          g.font = `600 14px ${SANS}`;
          g.fillText(fit(g, small, w - 14), w / 2, 18 + sink);
        }
        g.font = `800 16px ${SANS}`;
        g.fillText(fit(g, large, w - 14), w / 2, (small ? 35 : h / 2 + 6) + sink);
      },
    });
    surface.object.position.set(x, bottom + height / 2, 0);
    surface.object.rotation.x = -0.35;
    object.add(surface.object);
    return surface;
  }

  const model = (): Words => {
    const setup = agent.setup();
    const level = setup && setup.level !== "auto" ? levelName(setup.level) : "";
    return [t("Model"), setup?.modelName ?? "", level];
  };
  const project = (): string => {
    const open = agent.current().project;
    return open ? open.name || t("Without a project") : "";
  };

  tag("new", host.newChat, () => ["", t("New chat")]);
  const changing = [
    tag(
      "project",
      () => host.open("project"),
      () => [t("Project"), project()],
    ),
    tag(
      "chat",
      () => host.open("chat"),
      () => [t("Chat"), title()],
    ),
    tag("model", () => host.open("model"), model),
    tag(
      "settings",
      () => host.open("settings"),
      () => {
        const setup = agent.setup();
        return [t("Settings"), setup ? DIFFICULTY_NAMES[setup.difficulty] : ""];
      },
    ),
  ];
  tag("screen", host.showScreen, () => ["", t("Computer screen")]);
  tag(
    "exercise",
    () => host.open("exercise"),
    () => ["", t("Exercise")],
  );

  // Each tag hangs on two wool cords from what is above it.
  const cord = new CylinderGeometry(0.0014, 0.0014, 1, 6);
  for (const [column, bottom, height, width] of Object.values(HANG)) {
    const above =
      Object.values(HANG)
        .map((one) => one[1])
        .filter((other) => other > bottom)
        .sort((a, b) => a - b)[0] ?? RAIL;
    for (const side of [-1, 1]) {
      const string = new Mesh(cord, matte(CORD));
      string.scale.y = above - bottom - height + 0.008;
      string.position.set(
        column + side * (width / 2 - 0.03),
        (above + bottom + height) / 2,
        -0.004,
      );
      object.add(string);
    }
  }
  const base = plank(0.362, 0.012, 0.06);
  base.position.y = 0.006;
  const rail = plank(0.352, 0.01, 0.016);
  rail.position.set(0, RAIL, -0.006);
  const posts = [-0.17, 0.17].map((x) => {
    const post = plank(0.012, RAIL, 0.012);
    post.position.set(x, RAIL / 2, -0.006);
    return post;
  });
  object.add(contactShadow(0.36, 0.07), base, rail, ...posts);

  const redraw = () => {
    for (const one of changing) one.redraw();
  };

  return {
    object,
    title,
    named(id, next) {
      titles.set(id, next);
      redraw();
    },
    async refresh() {
      redraw();
      const { chat } = agent.current();
      try {
        const found = (await agent.findChats("", 0)).chats.find((one) => one.id === chat);
        // A chat nothing has been asked in yet has no title.
        if (!found?.title) return;
        titles.set(found.id, found.title);
        redraw();
      } catch {
        // The title that is known stays until the next change.
      }
    },
  };
}
