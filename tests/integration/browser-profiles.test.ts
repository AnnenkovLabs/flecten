import { expect, test } from "bun:test";
import { PasskeyRequests } from "../../js/browser/passkey-requests";
import type { SiteLogin } from "../../js/browser/vault";

/** Profiles in real browsers are tested in `crates/browser/tests`, where the vault is. */

const passkey = (id: string, profile?: string): SiteLogin => ({
  id,
  title: "Shop",
  site: "shop.example",
  username: id,
  use: "always",
  profile,
  hasPassword: false,
  hasCode: false,
  passkeys: ["shop.example"],
});

test("never offers nor signs with a passkey of another profile", async () => {
  let all = [passkey("ann"), passkey("bob", "w1")];
  const profiles = { main: "main", w1: "Work" };
  const vault = {
    known: async () =>
      all.map(({ id, username, profile }) => ({
        id,
        username,
        passkeys: 1,
        ...(profile ? { profile } : {}),
      })),
    logins: async () => ({ logins: all, profiles }),
    approve: async () => undefined,
    createPasskey: async () => ({}),
    signPasskey: async () => ({}),
  };
  const passkeys = new PasskeyRequests(vault, () => undefined, "main");
  const get = () =>
    passkeys.handlers
      .get({
        origin: "https://shop.example",
        options: { challenge: "Yw" },
        conditional: false,
        signal: new AbortController().signal,
      } as never)
      .then(
        () => "signed",
        (error: Error) => error.name,
      );
  const first = get();
  while (!passkeys.shown) await Bun.sleep(5);
  expect(passkeys.shown.logins.map((entry) => entry.username)).toEqual(["ann"]);
  // A window that names another login is refused.
  await passkeys.person(passkeys.shown.id, "bob");
  expect(await first).toBe("NotAllowedError");

  all = all.filter(({ id }) => id === "bob");
  void get();
  while (!passkeys.notice()) await Bun.sleep(5);
  expect(passkeys.shown).toBeUndefined();
  const answer = await passkeys.answer(1, async () => undefined);
  expect(answer).toMatchObject({ ok: false });
  expect(answer.note).toContain("belongs to the profile Work");
});
