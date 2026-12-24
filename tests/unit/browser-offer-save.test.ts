import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openVault } from "../../src/browser/logins";
import { SaveOffers } from "../../src/browser/offer-save";

/** The vault must never reach the system keychain or the real home from a test. */
const ISOLATED = ["FLECTEN_SECRET_BACKEND", "HOME", "USERPROFILE"] as const;

describe("the offer to save a sign-in the person typed", () => {
  const before = ISOLATED.map((name) => [name, process.env[name]] as const);
  let folder: string;

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "flb-"));
    process.env.FLECTEN_SECRET_BACKEND = "file";
    process.env.HOME = folder;
    process.env.USERPROFILE = folder;
  });

  afterAll(async () => {
    await rm(folder, { recursive: true, force: true });
    for (const [name, value] of before) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  });

  test("offers what is new, saves on a yes, and keeps quiet after a never", async () => {
    const vault = openVault(folder);
    const offers = new SaveOffers(vault, join(folder, "never-save"), () => undefined);
    const sent = (password: string) =>
      offers.submitted("https://www.shop.example/in", { username: "ann", password });

    // A name alone on the first page of a two-page sign-in.
    await offers.submitted("https://shop.example/", { username: "ann", password: "" });
    await offers.submitted("https://shop.example/pw", { username: "", password: "first-pass" });
    expect(offers.offer).toMatchObject({ site: "shop.example", username: "ann", update: false });
    await offers.choose(offers.offer?.id ?? "", "save");
    expect(offers.offer).toBeUndefined();
    expect(await vault.passwordsFor("shop.example")).toEqual([
      { site: "shop.example", username: "ann", password: "first-pass" },
    ]);

    await sent("first-pass");
    expect(offers.offer).toBeUndefined();
    await sent("second-pass");
    expect(offers.offer?.update).toBe(true);
    await offers.choose(offers.offer?.id ?? "", "never");
    await sent("third-pass");
    expect(offers.offer).toBeUndefined();
  });
});
