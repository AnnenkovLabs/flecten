import { describe, expect, test } from "bun:test";
import { classifyErrorCard } from "../../ui/src/lib/run-errors";

describe("UI classifyErrorCard mapping", () => {
  test("maps every non-retryable error category to its dedicated mascot card", () => {
    expect(
      classifyErrorCard({ kind: "error", id: "1", text: "", providerCode: "insufficient_credits" })
        .kind,
    ).toBe("billing");
    expect(
      classifyErrorCard({ kind: "error", id: "2", text: "", providerCode: "payment_required" })
        .kind,
    ).toBe("billing");
    expect(
      classifyErrorCard({ kind: "error", id: "3", text: "", providerCode: "authentication_error" })
        .kind,
    ).toBe("auth");
    expect(
      classifyErrorCard({ kind: "error", id: "4", text: "", providerCode: "permission_error" })
        .kind,
    ).toBe("permission");
    expect(
      classifyErrorCard({ kind: "error", id: "5", text: "", providerCode: "not_found_error" }).kind,
    ).toBe("not_found");
    expect(
      classifyErrorCard({
        kind: "error",
        id: "6",
        text: "",
        providerCode: "content_policy_violation",
      }).kind,
    ).toBe("content_policy");
    expect(
      classifyErrorCard({ kind: "error", id: "7", text: "", providerCode: "invalid_request_error" })
        .kind,
    ).toBe("invalid_request");
    expect(
      classifyErrorCard({
        kind: "error",
        id: "8",
        text: "",
        providerCode: "context_length_exceeded",
      }).kind,
    ).toBe("context_length");
  });
});
