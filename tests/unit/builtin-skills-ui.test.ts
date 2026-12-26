import { describe, expect, test } from "bun:test";
import { toolSubject } from "../../ui/src/lib/tool-presentation";

describe("built-in skills", () => {
  test("formats UI labels for skill resources", () => {
    expect(
      toolSubject({
        id: "1",
        name: "skill",
        args: { name: "convert-plugin", resource: "references/pi.md" },
      }),
    ).toBe("convert-plugin: references/pi.md");
  });
});
