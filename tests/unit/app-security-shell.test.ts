import { describe, expect, test } from "bun:test";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { isTrustedSenderUrl, validateAgentCommand, MAX_COMMAND_BYTES } =
  require("../../shell/preload.cjs") as {
    isTrustedSenderUrl(url: string, devOrigin?: string | null): boolean;
    validateAgentCommand(
      command: unknown,
      allowedTypes?: Set<string> | null,
      maxBytes?: number,
    ): string;
    MAX_COMMAND_BYTES: number;
  };

describe("shell sender validation", () => {
  test("accepts only the app frame or the configured dev origin", () => {
    expect(isTrustedSenderUrl("flecten://app/index.html")).toBe(true);
    expect(isTrustedSenderUrl("flecten://app")).toBe(true);
    expect(isTrustedSenderUrl("file:///tmp/index.html")).toBe(false);
    expect(isTrustedSenderUrl("file:///tmp/index.html", "null")).toBe(false);
    expect(isTrustedSenderUrl("https://evil.test/index.html")).toBe(false);
    expect(isTrustedSenderUrl("flecten://other/index.html")).toBe(false);
    expect(isTrustedSenderUrl("not a url")).toBe(false);
    expect(isTrustedSenderUrl("https://dev.test:5173/index.html", "https://dev.test:5173")).toBe(
      true,
    );
    expect(isTrustedSenderUrl("https://other.test/index.html", "https://dev.test:5173")).toBe(
      false,
    );
  });

  test("rejects malformed and oversized commands", () => {
    const types = new Set(["run", "settings.save"]);
    expect(validateAgentCommand({ type: "run", prompt: "hello" }, types)).toBe("");
    expect(validateAgentCommand({ type: "shell", prompt: "x" }, types)).toContain(
      "unknown command",
    );
    expect(validateAgentCommand({ type: "run", prompt: "x", requestId: 5 }, types)).toContain(
      "requestId",
    );
    expect(validateAgentCommand({ type: "run", prompt: "x".repeat(200_001) }, types)).toContain(
      "prompt",
    );
    expect(
      validateAgentCommand(
        { type: "settings.save", config: { padding: "x".repeat(MAX_COMMAND_BYTES) } },
        types,
      ),
    ).toContain("too large");
  });
});
