/** What plays do: time, sentences, sheets, layout, hands. */
import * as THREE from "three";
import { accepted, type Case, drawn, expect, matchesError, mesh, rayAt, sleep } from "./case-kit";
import { SCENES } from "./scenes";

const world = (o: THREE.Object3D) => {
  o.updateWorldMatrix(true, false);
  return o.getWorldPosition(new THREE.Vector3());
};

/** The play must be refused by the author's own mistake, with the expected error text. */
const mistake = (id: string, name: string, code: string, expected: string | string[]): Case => ({
  id,
  name,
  async run(context) {
    const result = await context.run(code);
    expect(!result.ok, "accepted");
    expect(matchesError(result.error, expected), `wrong error: ${result.error}`);
    return result.error;
  },
});

export const PLAY_CASES: Case[] = [
  ...Object.keys(SCENES).map(
    (name): Case => ({
      id: name,
      name: `scene ${name} plays with a clean layout`,
      async run(context) {
        context.stage.clear();
        const began = performance.now();
        await accepted(context, SCENES[name]!);
        return `${drawn(context).length} objects, ${((performance.now() - began) / 1000).toFixed(1)} s`;
      },
    }),
  ),
  {
    id: "time",
    name: "say, move, wait and all run in order",
    async run(context) {
      context.stage.clear();
      context.said.length = 0;
      const began = performance.now();
      await accepted(
        context,
        `${mesh}await say("one");
await all(say("two"), move(m, { to: [0.2, 0.05, 0], hop: true }, 1.2));
await wait(0.3);
await move(m, { turn: 90, scale: 1.5 }, 0.3);
await say("three");`,
      );
      const took = performance.now() - began;
      const box = drawn(context)[0]!;
      expect(context.said.map((s) => s.text).join() === "one,two,three", "wrong sentences");
      expect(
        context.said[2]!.at - context.said[1]!.at > 1700,
        `three came after ${Math.round(context.said[2]!.at - context.said[1]!.at)} ms`,
      );
      expect(Math.abs(box.matrix.elements[12]! - 0.2) < 1e-3, `x ${box.matrix.elements[12]}`);
      expect(Math.abs(Math.hypot(...box.matrix.elements.slice(0, 3)) - 1.5) < 0.01, "not scaled");
      return `${(took / 1000).toFixed(1)} s for three sentences, a hop, a pause and a turn`;
    },
  },
  {
    id: "abort",
    name: "an aborted play ends at once and keeps its picture",
    async run(context) {
      context.stage.clear();
      const abort = new AbortController();
      const running = context.run(
        'await step("A long story that goes on."); await wait(30);',
        abort.signal,
      );
      await sleep(700);
      const began = performance.now();
      abort.abort();
      const result = await running;
      expect(!result.ok && result.error === "aborted", JSON.stringify(result));
      expect(performance.now() - began < 50, "slow to abort");
      expect(drawn(context).length === 1, "picture gone");
      context.stage.clear();
      expect(!context.stage.showing, "still showing after clear");
      // It sinks into the table for 350 ms before it is freed.
      await sleep(600);
      expect(drawn(context).length === 0, "clear left something");
      return "resolved at once, picture kept until clear";
    },
  },
  {
    id: "replace",
    name: "a new play replaces the old one",
    async run(context) {
      context.stage.clear();
      const first = context.run('await step("First."); await wait(30);');
      await sleep(600);
      await accepted(context, 'await step("Second.");');
      const old = await first;
      expect(!old.ok && old.error === "replaced by a newer play", JSON.stringify(old));
      await sleep(600);
      expect(drawn(context).length === 1, `${drawn(context).length} sheets left`);
      await accepted(context, 'await say("Only words.");');
      await sleep(600);
      expect(
        drawn(context).length === 0 && !context.stage.showing,
        "words alone left something on the table",
      );
      return "old play resolved, picture swapped; words alone leave the table empty";
    },
  },
  {
    id: "grab",
    name: "a sheet is taken closer and returns",
    async run(context) {
      context.stage.clear();
      await accepted(context, 'await step("Take me.");');
      await sleep(700);
      const sheet = drawn(context)[0]!;
      const home = world(sheet);
      const hand = context.hands[1];
      const from = new THREE.Vector3(0.2, 1.05, 0);
      hand.active = true;
      hand.ray.lookAt(from, home, new THREE.Vector3(0, 1, 0)).setPosition(from);
      hand.tip.copy(from);
      hand.squeeze = 1;
      context.stage.touch(rayAt(sheet), hand);
      await sleep(700);
      const held = world(sheet);
      expect(
        held.distanceTo(from) < home.distanceTo(from) - 0.2,
        `held ${held.distanceTo(from).toFixed(2)} m from the hand`,
      );
      hand.squeeze = 0;
      hand.active = false;
      await sleep(900);
      expect(world(sheet).distanceTo(home) < 0.005, "did not return");
      return `came from ${home.distanceTo(from).toFixed(2)} m to ${held.distanceTo(from).toFixed(2)} m and returned`;
    },
  },
  {
    id: "lift",
    name: "a line rises from its sheet",
    async run(context) {
      context.stage.clear();
      await accepted(
        context,
        'const c = code("a();\\nb();\\nc();"); await step("This line.", c); c.lift(2); await wait(1);',
      );
      await sleep(300);
      const [, page, line] = drawn(context)
        .sort((a, b) => a.userData.stageId - b.userData.stageId)
        .concat()
        .sort((a, b) => world(a).z - world(b).z);
      expect(line && page, `${drawn(context).length} sheets`);
      expect(
        world(line).z - world(page).z > 0.025,
        `line only ${(world(line).z - world(page).z).toFixed(3)} m out`,
      );
      return `the line stands ${(100 * (world(line).z - world(page).z)).toFixed(0)} cm in front of its page`;
    },
  },
  {
    id: "one-step",
    name: "only the step being told stands on the table",
    async run(context) {
      context.stage.clear();
      await accepted(
        context,
        'const c = code("a();\\nb();"); await step("One.", c); await step("Two.", c); await step("Three.", text("3"));',
      );
      await sleep(900);
      const seen = drawn(context).filter((sheet) => sheet.visible);
      expect(seen.length === 2, `${seen.length} sheets on the table instead of 2`);
      return "the last sentence and its value, nothing older";
    },
  },
  {
    id: "large",
    name: "too much at once is shrunk, not refused",
    async run(context) {
      context.stage.clear();
      await accepted(
        context,
        'const c = Array.from({ length: 14 }, (_, i) => "const value" + i + " = await source.read(" + i + ");").join("\\n"); for (const n of [1, 2, 3]) await step("Part " + n + " of a long file.", code(c, { language: "ts" }));',
      );
      return `${drawn(context).length} sheets fit`;
    },
  },
  {
    id: "poster",
    name: "poster returns four pictures",
    async run(context) {
      context.stage.clear();
      await accepted(context, SCENES["page-en"]!);
      const shots = await context.stage.poster();
      expect(
        shots.length === 4 &&
          shots.every((s) => s.startsWith("data:image/png;base64,") && s.length > 5000),
        `${shots.length} shots`,
      );
      expect(shots[0] !== shots[3], "first and last are the same");
      return `4 PNGs, ${shots.map((s) => Math.round(s.length / 1365)).join(", ")} kB`;
    },
  },
  mistake(
    "bad-picture",
    "unknown picture lists the known ones",
    'picture("shot");',
    'there is no picture "shot"; the pictures are: "before", "after" (line 1)',
  ),
  mistake(
    "long-code",
    "15 lines of code",
    'code(Array.from({ length: 15 }, () => "x").join("\\n"));',
    "at most 14 lines, got 15",
  ),
  mistake(
    "bad-line",
    "highlight past the end",
    'code("a", { highlight: [2] });',
    "there is no line 2",
  ),
  mistake(
    "bad-option",
    "unknown option",
    'text("a", { fontSize: 1 });',
    'unknown option "fontSize"',
  ),
  mistake(
    "dark-ink",
    "text too dark for felt",
    'await step("x", text("dim", { color: "#555555" }));',
    "cannot be read on dark felt",
  ),
  mistake(
    "layout-outside",
    "placed off the stage",
    'const t = text("Far away"); t.position.set(0.9, 0.3, 0); await step("Look.", t);',
    ['text "Far away" (line 1) reaches ', " cm past the right"],
  ),
  mistake(
    "layout-overlap",
    "one sheet in front of another",
    'const a = text("Behind"), b = text("In front of it"); a.position.set(0, 0.2, -0.05); b.position.set(0, 0.22, 0.08); scene.add(a, b);',
    ['text "Behind" (line 1) is ', " percent hidden ", ' behind text "In front of it"'],
  ),
  mistake(
    "layout-small",
    "too far to read",
    'const c = code("x = 1"); c.scale.setScalar(0.3); c.position.set(0, 0.2, 0); scene.add(c);',
    ["letters ", " degrees tall"],
  ),
  mistake(
    "layout-float",
    "a mesh in the air",
    `${mesh}m.position.y = 0.3;`,
    "floats 25 cm above the table",
  ),
  mistake("layout-sunk", "a mesh in the table", `${mesh}m.position.y = 0;`, "is sunk 5 cm"),
  mistake(
    "layout-unshown",
    "made but never shown",
    'await step("x");\ncode("y");',
    "what line 2 made was never shown",
  ),
];
