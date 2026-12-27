import { Group, Object3D, Vector3 } from "three";
import type { Frame, Hand, Touch } from "../contracts";
import { language as uiLanguage } from "../text";
import { createEditor } from "./editor";
import { createLine } from "./keyboard-line";
import { CAP, createKeycaps, DEPTH, type Keycaps, WIDTH } from "./keycaps";
import { BOARD_LANGUAGES, type BoardLanguage, rows } from "./layouts";
import { contactShadow, plank } from "./materials";
import { rest } from "./place";
import { tap } from "./sound";
import { createSuggestions } from "./words";

export interface KeyboardHost {
  send(text: string): void;
  interrupt(): void;
  closed(): void;
  words(): readonly string[];
}

export interface Keyboard {
  object: Group;
  open(language?: BoardLanguage): void;
  close(): void;
  /** Puts back a sentence that did not reach the agent, after anything already typed. */
  restore(text: string): void;
  /** The same keys for a question of the board: Enter gives `done` the text, closing gives it nothing. */
  ask(title: string, initial: string, done: (text: string | undefined) => void): void;
  /** A spoken sentence answers the open question; false when nothing was asked. */
  answer(text: string): boolean;
  readonly shown: boolean;
  update(frame: Frame): void;
}

export function createKeyboard(touch: Touch, host: KeyboardHost): Keyboard {
  const object = new Group();
  const board = new Group();
  const editor = createEditor();
  const suggestions = createSuggestions(host.words);
  const local = new Vector3();
  const before = new Vector3();
  const strikers = [0, 1].map(() => ({ armed: true, key: -1, held: 0, repeat: 0 }));
  // The keys start in the language of the headset when there is a layout for it.
  let language: BoardLanguage = BOARD_LANGUAGES.find((one) => one === uiLanguage()) ?? "en";
  let shift = false;
  let caps: Keycaps;
  let slide = 0;
  let open = false;
  let started = 0;
  let speed = 0;
  let speedLeft = 0;
  /** What the board asks, and the sentence for the agent that waits meanwhile. */
  let question: { title: string; done(text: string | undefined): void; draft: string } | undefined;
  const top = createLine(touch, editor, suggestions, () => ({
    language,
    title: question?.title,
    speed: speedLeft > 0 && !question ? speed : undefined,
  }));
  const line = top.board;
  // The input board stands behind the tray; the holder takes the tray's tilt back out.
  const stand = new Group();
  stand.position.set(0, 0.002, -DEPTH / 2 - 0.022);
  stand.rotation.x = -0.26;
  stand.add(line.object);

  function build(): void {
    caps?.dispose();
    caps = createKeycaps(rows(language));
    board.add(caps.caps, caps.labels);
    for (const striker of strikers) striker.key = -1;
  }

  /** Ends the question and gives the person's own sentence back to the line. */
  function settle(text: string | undefined): void {
    const asked = question;
    if (!asked) return;
    question = undefined;
    editor.clear();
    editor.insert(asked.draft);
    top.fit();
    close();
    asked.done(text);
  }

  function close(): void {
    if (question) {
      settle(undefined);
      return;
    }
    if (!open) return;
    open = false;
    tap("slide", 0.6);
    host.closed();
  }

  function show(): void {
    if (open) return;
    open = true;
    object.visible = true;
    tap("slide", 0.8);
    line.redraw();
  }

  function submit(): void {
    const text = editor.text.trim();
    if (!text) return;
    if (question) {
      settle(text);
      return;
    }
    const minutes = (performance.now() - started) / 60000;
    speed = Math.round(text.length / 5 / Math.max(minutes, 1 / 60));
    speedLeft = 6;
    suggestions.learn(text);
    editor.clear();
    started = 0;
    host.send(text);
  }

  const commands: Record<string, () => void> = {
    escape: close,
    tab: () => {
      const [word] = suggestions.suggest(editor.prefix(), language);
      if (word) editor.complete(word);
    },
    interrupt: () => host.interrupt(),
    left: () => editor.move(-1),
    right: () => editor.move(1),
    up: () => editor.move(-editor.text.length),
    down: () => editor.move(editor.text.length),
    shift: () => (shift = !shift),
    backspace: () => editor.backspace(),
    space: () => editor.insert(" "),
    send: submit,
    language: () => {
      language = BOARD_LANGUAGES[(BOARD_LANGUAGES.indexOf(language) + 1) % BOARD_LANGUAGES.length]!;
      build();
    },
  };

  function strike(index: number, hand: Hand): void {
    const key = caps.keys[index];
    if (!key) return;
    started ||= performance.now();
    tap("key", 0.55, key.id === "space" ? 0.7 : key.command ? 0.85 : 1);
    hand.haptic(0.35, 14);
    if (key.command) commands[key.id]?.();
    else {
      editor.insert(shift ? key.id.toLocaleUpperCase(language) : key.id);
      shift = false;
    }
    line.redraw();
  }

  const tray = plank(WIDTH + 0.03, 0.014, DEPTH + 0.028);
  tray.position.y = -0.007;
  board.add(tray, stand);
  build();
  // A plane on top of the keys, so that the laser and the finger see them from their front.
  const keys = new Object3D();
  keys.rotation.x = -Math.PI / 2;
  board.add(keys);
  // The finger types by itself below; here it only takes the key so the laser stays out.
  touch.add({
    object: keys,
    spots: () => caps.spots,
    snap: 0.6,
    press(hand, at, byRay) {
      if (!byRay) return;
      board.worldToLocal(local.copy(at));
      const index = caps.at(local.x, local.z);
      if (index < 0) return;
      caps.sink(index, true);
      setTimeout(() => caps.sink(index, false), 110);
      strike(index, hand);
    },
  });
  board.rotation.x = 0.26;
  board.position.y = 0.04;
  object.add(contactShadow(WIDTH, DEPTH, 0.35), board);
  object.visible = false;

  function press(side: 0 | 1, hand: Hand, tip: Vector3, previous: Vector3, dt: number): void {
    const state = strikers[side]!;
    board.worldToLocal(local.copy(tip));
    board.worldToLocal(before.copy(previous));
    if (!state.armed) {
      // Hysteresis: the finger must come well up again before the next strike.
      if (local.y > CAP + 0.006) {
        state.armed = true;
        if (state.key >= 0) caps.sink(state.key, false);
        state.key = -1;
      } else if (state.key >= 0 && caps.keys[state.key]?.id === "backspace") {
        state.held += dt;
        if (state.held > 0.45) {
          state.repeat += dt;
          if (state.repeat > 0.07) {
            state.repeat = 0;
            editor.backspace();
            tap("key", 0.3);
            line.redraw();
          }
        }
      }
      return;
    }
    if (local.y >= CAP || local.y < -0.05 || before.y < CAP - 0.001) return;
    const index = caps.at(local.x, local.z);
    if (index < 0) return;
    state.armed = false;
    state.key = index;
    state.held = state.repeat = 0;
    caps.sink(index, true);
    strike(index, hand);
  }

  return {
    object,
    open(next) {
      if (next && next !== language) {
        language = next;
        build();
      }
      show();
    },
    ask(title, initial, done) {
      question = { title, done, draft: question?.draft ?? editor.text };
      editor.clear();
      editor.insert(initial);
      top.fit();
      show();
      line.redraw();
    },
    answer(text) {
      if (!question) return false;
      settle(text.trim());
      return true;
    },
    close,
    restore(text) {
      if (question) {
        question.draft = question.draft ? `${question.draft} ${text}` : text;
        return;
      }
      editor.insert(editor.text ? ` ${text}` : text);
      top.fit();
      line.redraw();
    },
    get shown() {
      return open;
    },
    update(frame) {
      if (speedLeft > 0) {
        speedLeft -= frame.dt;
        if (speedLeft <= 0) line.redraw();
      }
      const target = open ? 1 : 0;
      if (slide !== target) {
        slide = Math.min(1, Math.max(0, slide + (open ? frame.dt : -frame.dt) / 0.3));
        const ease = 1 - (1 - slide) ** 3;
        // Comes out from the edge of the table.
        board.position.z = (1 - ease) * 0.22;
        object.scale.setScalar(0.85 + 0.15 * ease);
        object.visible = slide > 0;
      }
      for (const side of [0, 1] as const) {
        const hand = frame.hands[side];
        if (open && slide === 1 && hand.active)
          press(side, hand, hand.tip, hand.previousTip, frame.dt);
      }
    },
  };
}
