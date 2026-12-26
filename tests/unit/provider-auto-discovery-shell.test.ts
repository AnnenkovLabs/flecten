import { describe, expect, test } from "bun:test";
import { cleanProviderBaseUrl } from "../../shared/provider-url";

describe("ultra-smart base URL cleaner", () => {
  test("rejects unsupported schemes and non-hosts", () => {
    expect(cleanProviderBaseUrl("ftp://example.com")).toEqual({
      ok: false,
      error: "unsupported_scheme",
    });
    expect(cleanProviderBaseUrl("not-a-url")).toEqual({ ok: false, error: "invalid" });
    expect(cleanProviderBaseUrl("   ")).toEqual({ ok: false, error: "empty" });
  });
});
