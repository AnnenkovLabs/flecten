import { describe, expect, test } from "bun:test";
import { Control } from "../../src/browser/control";

const REQUEST = { kind: "code" as const, text: "Enter the code", site: "a.example", pageId: 1 };
const nothing = () => undefined;

function asked() {
  const control = new Control("agent", nothing, nothing);
  let ended = "";
  const waiting = control.ask(REQUEST, new AbortController().signal, nothing).then((how) => {
    ended = how;
    return how;
  });
  control.take("https://a.example/");
  return { control, waiting, ended: () => ended };
}

describe("a request to the person", () => {
  test("stays open when the window goes away, and only giving control back completes it", async () => {
    const { control, waiting, ended } = asked();
    control.leave();
    await Bun.sleep(5);
    expect(control.holder).toBe("agent");
    expect(control.handoff?.text).toBe("Enter the code");
    expect(control.agentWaits).toBe(true);
    expect(ended()).toBe("");
    control.give();
    expect(await waiting).toBe("given");
    expect(control.handoff).toBeUndefined();
  });

  test("ends as declined", async () => {
    const { control, waiting } = asked();
    control.decline(control.handoff?.id ?? "");
    expect(await waiting).toBe("declined");
  });

  test("without a request, going away gives control back", () => {
    const control = new Control("person", nothing, nothing);
    control.leave();
    expect(control.holder).toBe("agent");
  });
});
