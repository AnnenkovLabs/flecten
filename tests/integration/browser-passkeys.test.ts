import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createHash, createPublicKey, verify } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { type Browser, chromium, type Frame, firefox } from "playwright-core";
import { installedBrowser } from "../../src/browser/installed";
import { openVault } from "../../src/browser/logins";
import { installPasskeys, type PasskeyRequest } from "../../src/browser/passkeys";

const CAMOUFOX =
  process.env.FLECTEN_CAMOUFOX_PATH ??
  join(homedir(), ".cache/camoufox/browsers/official/159.0-beta.48-712e6b1c/camoucat-bin");
const engines = [
  { name: "Chrome", type: chromium, path: installedBrowser() },
  { name: "Camoufox", type: firefox, path: existsSync(CAMOUFOX) ? CAMOUFOX : undefined },
];
/** The vault must never reach the system keychain from a test. */
const before = process.env.FLECTEN_SECRET_BACKEND;

const text = (value: string) => Buffer.from(value, "base64url");

/** The site's own script: what a real page does, in the page's own world. */
const SITE = `<title>Passkeys</title>
<button id="make">Register</button><button id="sign">Sign in</button>
<button id="quiet">Autofill</button><output></output>
<script>
const bytes = (buffer) => Array.from(new Uint8Array(buffer));
const utf = (value) => new TextEncoder().encode(value);
const show = (value) => { document.querySelector("output").textContent = JSON.stringify(value); };
const on = (id, run) => {
  document.getElementById(id).onclick = () => run().then(show, (error) => show(error.name));
};
on("make", async () => {
  const credential = await navigator.credentials.create({ publicKey: {
    rp: { name: "Local" },
    user: { id: utf("u1"), name: "ann", displayName: "Ann" },
    challenge: utf("register"),
    pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    extensions: { credProps: true },
  } });
  return {
    id: credential.toJSON().id,
    key: bytes(credential.response.getPublicKey()),
    real: credential instanceof PublicKeyCredential,
    results: credential.getClientExtensionResults(),
    platform: await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(),
    leaked: Object.keys(globalThis).filter((key) => key.startsWith("__passkey_")),
  };
});
const sign = async (extra) => {
  const { response } = await navigator.credentials.get({
    ...extra,
    publicKey: { challenge: utf("sign-in") },
  });
  return {
    data: bytes(response.authenticatorData),
    client: bytes(response.clientDataJSON),
    signature: bytes(response.signature),
    user: new TextDecoder().decode(response.userHandle),
  };
};
on("sign", () => sign({}));
on("quiet", () => sign({ mediation: "conditional" }));
</script>`;

/** Clicks a button of the site and reads what its script then shows. */
async function press(frame: Frame, id: string) {
  await frame.evaluate("document.querySelector('output').textContent = ''");
  await frame.click(`#${id}`);
  await frame.waitForSelector("output:not(:empty)", { state: "attached" });
  return JSON.parse((await frame.textContent("output")) ?? "null");
}

for (const { name, type, path } of engines) {
  describe.skipIf(!path)(`passkeys in ${name}`, () => {
    let folder: string;
    let server: ReturnType<typeof Bun.serve>;
    let browser: Browser;
    let origin: string;
    const asked: Pick<PasskeyRequest, "origin" | "conditional">[] = [];

    beforeAll(async () => {
      process.env.FLECTEN_SECRET_BACKEND = "file";
      folder = await mkdtemp(join(tmpdir(), "flpk-"));
      server = Bun.serve({
        port: 0,
        hostname: "127.0.0.1",
        fetch: (request) => {
          const inner = new URL(request.url).searchParams.get("inner");
          const frame = inner ? `<iframe src="${inner}"></iframe>` : "";
          return new Response(SITE + frame, {
            headers: {
              "content-type": "text/html",
              // The patch must not depend on what the site's policy lets scripts do.
              "content-security-policy": "script-src 'unsafe-inline'",
            },
          });
        },
      });
      origin = `http://localhost:${server.port}`;
      browser = await type.launch({
        executablePath: path as string,
        headless: true,
        env: { ...process.env, CAMOU_CONFIG_1: JSON.stringify({ allowMainWorld: true }) },
      });
    }, 30_000);

    afterAll(async () => {
      await browser?.close();
      server?.stop(true);
      if (before === undefined) delete process.env.FLECTEN_SECRET_BACKEND;
      else process.env.FLECTEN_SECRET_BACKEND = before;
      await rm(folder, { recursive: true, force: true });
    }, 30_000);

    test("registers, signs in from the page and a frame, and waits when conditional", async () => {
      const vault = openVault(folder);
      const context = await browser.newContext();
      const chosen = Promise.withResolvers<void>();
      await installPasskeys(context, {
        create: (request) => vault.createPasskey(request.options, request.origin),
        get: async (request) => {
          asked.push({ origin: request.origin, conditional: request.conditional });
          if (request.conditional) await chosen.promise;
          return vault.signPasskey(request.options, request.origin);
        },
      });
      const page = await context.newPage();
      await page.goto(`${origin}/?inner=/`);

      const made = await press(page.mainFrame(), "make");
      expect(made).toMatchObject({
        real: true,
        platform: true,
        results: { credProps: { rk: true } },
        leaked: [],
      });
      expect(made.id).toBeString();
      const key = createPublicKey({ key: Buffer.from(made.key), format: "der", type: "spki" });

      const child = page.frames()[1];
      if (!child) throw new Error("no frame");
      for (const target of [page.mainFrame(), child]) {
        const got = await press(target, "sign");
        const client = JSON.parse(Buffer.from(got.client).toString());
        expect(client).toMatchObject({ type: "webauthn.get", origin });
        expect(text(client.challenge).toString()).toBe("sign-in");
        const data = Buffer.from(got.data);
        const hash = (value: string | Buffer) => createHash("sha256").update(value).digest();
        expect(data.subarray(0, 32)).toEqual(hash("localhost"));
        const signed = Buffer.concat([data, hash(Buffer.from(got.client))]);
        expect(verify("sha256", signed, key, Buffer.from(got.signature))).toBe(true);
        expect(got.user).toBe("u1");
      }

      // A conditional request stays open until someone chooses.
      const quiet = press(page.mainFrame(), "quiet");
      await Bun.sleep(300);
      expect(await page.textContent("output")).toBe("");
      chosen.resolve();
      expect((await quiet).user).toBe("u1");
      expect(asked.at(-1)).toEqual({ origin, conditional: true });

      // A frame of another site may not ask unless the page allows it.
      await page.goto(`${origin}/?inner=http://127.0.0.1:${server.port}/`);
      const stranger = page.frames()[1];
      if (!stranger) throw new Error("no frame");
      const refused = await press(stranger, "sign");
      expect(refused).toBe("NotAllowedError");
      await context.close();
    }, 50_000);
  });
}
