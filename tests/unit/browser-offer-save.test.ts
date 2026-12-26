import { expect, test } from "bun:test";
import { SaveOffers } from "../../js/browser/offer-save";
import type { SentLogin } from "../../js/browser/vault";

test("offers what the core finds new, saves on a yes, and keeps quiet after a never", async () => {
  const saved = new Map<string, string>();
  const never = new Set<string>();
  const vault = {
    async offer({ site, username, password }: SentLogin) {
      if (never.has(site) || saved.get(username) === password) return undefined;
      return { site, update: saved.has(username) };
    },
    save: async ({ username, password }: SentLogin) => void saved.set(username, password),
    neverOffer: async (site: string) => void never.add(site),
  };
  const offers = new SaveOffers(vault, () => undefined, "main");
  const sent = (password: string) =>
    offers.submitted("https://www.shop.example/in", { username: "ann", password });

  // A name alone on the first page of a two-page sign-in.
  await offers.submitted("https://shop.example/", { username: "ann", password: "" });
  await offers.submitted("https://shop.example/pw", { username: "", password: "first-pass" });
  expect(offers.offer).toMatchObject({ site: "shop.example", username: "ann", update: false });
  await offers.choose("another", "save");
  expect(saved.size).toBe(0);
  await offers.choose(offers.offer?.id ?? "", "save");
  expect(offers.offer).toBeUndefined();
  expect(saved.get("ann")).toBe("first-pass");

  await sent("first-pass");
  expect(offers.offer).toBeUndefined();
  // Enter reports a sign-in twice, as a key and as a form: that is one offer.
  const first = sent("second-pass").then(() => offers.offer?.id);
  await Promise.all([first, sent("second-pass")]);
  expect(offers.offer?.update).toBe(true);
  expect(offers.offer?.id).toBe(await first);
  await offers.choose(offers.offer?.id ?? "", "never");
  await sent("third-pass");
  expect(offers.offer).toBeUndefined();
});
