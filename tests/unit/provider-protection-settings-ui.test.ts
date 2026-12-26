import { expect, test } from "bun:test";
import type { ProviderGatewayInspection } from "../../shared/provider-protection";
import { ProviderProtectionDraft } from "../../ui/src/lib/settings/provider-protection.svelte";

const inspection: ProviderGatewayInspection = {
  gateway: "new-api",
  confidence: "confirmed",
  evidence: [{ id: "new-api-version", source: "/api/status", detail: "X-New-Api-Version header" }],
  checkedAt: "2026-11-17T12:00:00.000Z",
};

test("a decision is bound to the normalized endpoint and changing it asks again", async () => {
  let inspections = 0;
  const draft = new ProviderProtectionDraft(async () => {
    inspections++;
    return inspection;
  });
  const first = draft.inspect("https://relay.test/v1/");
  await Promise.resolve();
  draft.decide(false);
  const current = await first;
  expect(await draft.inspect("https://relay.test/v1", current)).toEqual(current);
  expect(inspections).toBe(1);
  const changed = draft.inspect("https://other.test/v1", current);
  await Promise.resolve();
  expect(draft.pending?.baseUrl).toBe("https://other.test/v1");
  draft.decide(true);
  expect((await changed)?.enabled).toBe(true);
  expect(inspections).toBe(2);
  expect(
    await new ProviderProtectionDraft(async () => ({
      ...inspection,
      gateway: "unknown",
      confidence: "unknown",
    })).inspect("https://unknown.test/"),
  ).toBeUndefined();
});
