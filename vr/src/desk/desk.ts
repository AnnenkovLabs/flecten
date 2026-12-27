import { Group, type Object3D } from "three";
import type { VrAgent } from "../client/types";
import type { AgentEvent, Frame, RoundResult, Touch, VoiceEvent } from "../contracts";
import { t } from "../text";
import { createArrange } from "./arrange";
import { createBell } from "./bell";
import { createCaption } from "./caption";
import { createCards } from "./cards";
import { createDelivery } from "./deliver";
import { createDuty } from "./duty";
import { squats } from "./gate";
import { createKeyTag } from "./key-tag";
import { createKeyboard } from "./keyboard";
import { createMenu } from "./menu";
import { createNotebook } from "./notebook";
import { face } from "./place";
import { createScreen } from "./screen";
import { createSlip } from "./slip";
import { calm, stateLine } from "./status";
import { createTags } from "./tags";

/** What the desk needs of the voice; the test page passes a stand-in. */
export interface DeskVoice {
  say(text: string): Promise<void>;
  hush(): void;
  on(listener: (event: VoiceEvent) => void): () => void;
}

export interface Desk {
  /** Sentences that cannot be spoken. Pass this to `createVoice`. */
  caption(text: string): void;
  listenTo(voice: DeskVoice): void;
  /** During a round the keys are put away and a card comes up in front of the person. */
  setPlaying(playing: boolean): void;
  /** A card waits for an answer or the keys are out: the hands are needed. */
  readonly busy: boolean;
  /** A menu board stands where the teammate shows things. */
  readonly menuOpen: boolean;
  update(frame: Frame): void;
  /** Another chat was opened from outside the desk: a door or a book. */
  opened(chat: string, title: string): void;
}

export interface DeskOptions {
  /** The table top centre, +z towards the person. The desk adds one group to it. */
  surface: Object3D;
  /** The world, for what must not move with the table. */
  scene: Object3D;
  agent: VrAgent;
  touch: Touch;
  /** Starts a round. */
  play(kind: RoundResult["kind"]): Promise<RoundResult>;
  /** The bell was pressed or a menu comes up: the table can be cleared. */
  stopped(): void;
}

/** Everything physical on the table. */
export function createDesk(options: DeskOptions): Desk {
  const { surface, scene, agent, touch } = options;
  const root = new Group();
  surface.add(root);
  const now = calm();
  let voice: DeskVoice | undefined;
  let playing = false;

  const unreachable = () => caption.show(t("Could not connect to your computer."));
  // A card the computer did not take comes back by itself.
  const cards = createCards(
    touch,
    (id, choice) => void agent.answer(id, choice).catch(unreachable),
  );
  const stop = () =>
    agent.stop().then(
      () => true,
      () => {
        caption.show(t("I could not stop the work."));
        return false;
      },
    );
  const notebook = createNotebook(touch, () => agent.changes());
  const bell = createBell(touch, () => {
    voice?.hush();
    void stop().then((done) => {
      if (!done) return;
      now.finished = "stopped";
      now.action = undefined;
      refresh();
    });
    options.stopped();
    refresh();
  });
  const tags = createTags(touch, agent, {
    showScreen: () => screen.toggle(),
    newChat: () => menu.newChat(),
    open: (kind) => menu.open(kind),
  });
  const screen = createScreen(touch);
  const caption = createCaption();
  const keyboard = createKeyboard(touch, {
    send: (text) => deliver(text, false),
    interrupt: () => void stop(),
    closed: () => {
      if (now.connection !== "unpaired") slip.hide();
      arrange();
    },
    words: () => agent.changes().map((one) => one.path.slice(one.path.lastIndexOf("/") + 1)),
  });
  const slip = createSlip(touch, () => openKeyboard());
  const menu = createMenu(touch, agent, {
    keyboard,
    title: tags.title,
    named: tags.named,
    changed,
    play: (kind) => void options.play(kind).catch(() => {}),
    squats,
    connected: () => now.connection === "online",
    taken: () => playing || cards.current !== undefined,
    refused: () => void voice?.say(t("I need your answer. It is on the card.")),
    clearTable: () => options.stopped(),
  });

  /** Another project or chat: what was said and done before does not belong here. */
  function changed(): void {
    slip.hide();
    caption.hide();
    now.finished = now.tests = now.action = undefined;
    notebook.refresh();
    void tags.refresh();
    refresh();
  }

  // Cards and the caption get a holder each: one to fly into the room, one to be put away.
  const spot = new Group();
  spot.add(cards.object);
  const captionSpot = new Group();
  captionSpot.add(caption.object);
  // All within a bent arm of the chair, and outside the arc where the teammate shows things.
  face(notebook.object, 0.39, 0, 0.29);
  face(bell.object, -0.29, 0, 0.35);
  face(tags.object, -0.4, 0, 0.27);
  face(menu.object, 0, 0.03, 0.235);
  keyboard.object.position.set(0, 0, 0.325);
  root.add(
    slip.object,
    spot,
    notebook.object,
    bell.object,
    tags.object,
    menu.object,
    keyboard.object,
    screen.object,
    captionSpot,
  );

  const tab = createKeyTag(touch, () => (keyboard.shown ? keyboard.close() : openKeyboard()));
  root.add(tab);

  const duty = createDuty((kind, first) => {
    void voice?.say(
      first
        ? t(
            "I have started working, and your round starts now. The B or Y button gives you a rest.",
          )
        : t("I am still working. The next round starts now."),
    );
    void options.play(kind).catch(() => {});
  });

  const layout = createArrange({
    root,
    scene,
    spot,
    captionSpot,
    caption,
    slip,
    tab,
    cards,
    menu,
    keyboard,
  });
  const arrange = layout.arrange;
  const delivery = createDelivery({
    agent,
    now,
    cards,
    slip,
    keyboard,
    caption,
    playing: () => playing,
    squat: () => {
      void voice?.say(t("Ten squats, then I start."));
      return options.play("squats");
    },
    refresh,
    lost(text, why) {
      keyboard.restore(text);
      openKeyboard();
      caption.show(why);
    },
  });
  const { deliver } = delivery;

  function openKeyboard(): void {
    if (playing) return;
    // The slip stays up only while one of its words is being fixed.
    if (!slip.picking) slip.hide();
    menu.close();
    keyboard.open();
    arrange();
  }

  function refresh(): void {
    now.holding = delivery.holding;
    notebook.setLine(stateLine(now));
    arrange();
  }

  function on(event: AgentEvent): void {
    switch (event.type) {
      case "connection":
        if (event.state === "unpaired") openKeyboard();
        if (event.state === "offline" && now.connection === "online")
          caption.show(t("No connection to your computer. I am trying again."));
        now.connection = event.state;
        if (event.state === "online") void tags.refresh();
        break;
      case "phase":
        // A new request starts a new story.
        if (now.phase === "idle" && event.phase !== "idle") {
          now.finished = undefined;
          now.tests = undefined;
        }
        now.phase = event.phase;
        if (event.phase === "idle") {
          now.action = undefined;
          void tags.refresh();
        }
        break;
      case "action":
        now.action = event.state === "running" ? event.label : undefined;
        if (event.state !== "running") notebook.refresh();
        break;
      case "tests":
        now.tests = event.passed;
        if (!event.passed) void voice?.say(t("The tests failed."));
        break;
      case "subagents":
        now.helpers = event.list.length;
        break;
      case "card":
        // A card goes before the menu and its question.
        menu.close();
        cards.show(event.card);
        screen.lightsOn();
        now.waiting = true;
        void voice?.say(t("I need your answer. It is on the card."));
        break;
      case "card.closed":
        cards.close(event.id);
        now.waiting = cards.current !== undefined;
        menu.setup();
        break;
      case "setup":
        void tags.refresh();
        menu.setup();
        break;
      case "answer":
        // The first answer gives a new chat its title.
        void tags.refresh();
        notebook.refresh();
        break;
      case "finished":
        if (now.finished !== "stopped") now.finished = event.ok ? "done" : "failed";
        now.action = undefined;
        notebook.refresh();
        break;
    }
    refresh();
  }

  agent.on(on);
  refresh();
  return {
    opened(chat, title) {
      if (title) tags.named(chat, title);
      changed();
    },
    caption: (text) => caption.show(text),
    get busy() {
      return cards.current !== undefined || keyboard.shown || menu.shown;
    },
    get menuOpen() {
      return menu.shown;
    },
    listenTo(next) {
      voice = next;
      next.on((event) => {
        if (event.type === "speech.started") now.listening = true;
        else if (event.type === "speech.ended") now.listening = false;
        else if (event.type === "heard") {
          if (keyboard.answer(event.text)) return refresh();
          if (event.chat !== undefined && event.chat !== agent.current().chat) {
            keyboard.restore(event.text);
            openKeyboard();
            caption.show(t("You changed chats. Your words are on the keyboard."));
          } else deliver(event.text, true);
        } else if (event.type === "failed") caption.show(event.error);
        else return;
        refresh();
      });
    },
    setPlaying(next) {
      playing = next;
      if (next) {
        duty.played();
        menu.close();
        keyboard.close();
      }
      refresh();
      if (!next) menu.setup();
    },
    update(frame) {
      if ((playing && cards.current !== undefined) !== layout.floating)
        layout.place(frame.head, playing);
      slip.update(frame.dt);
      caption.update(frame.dt);
      menu.update(frame.dt);
      // The menu and the keys share the middle of the table: opening one puts the other away.
      if (layout.menuCame) keyboard.close();
      if (layout.stale) arrange();
      const free = !playing && !cards.current && !keyboard.shown && !menu.shown && !now.listening;
      duty.update(frame.dt, now.phase, free);
      cards.update(frame.dt);
      notebook.update();
      bell.update(frame.dt);
      keyboard.update(frame);
      screen.update(frame);
    },
  };
}
