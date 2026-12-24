import { afterEach, beforeEach, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openExtensions } from "../../src/browser/extensions";
import {
  addedPermissions,
  permissionsOf,
  permissionWords,
} from "../../src/browser/extensions/permissions";
import { extensionTools } from "../../src/tools/browser/extensions";
import type { ToolContext } from "../../src/tools/types";
import { crx, ID, publicKey, zip } from "../fixtures/extension-packages";

const signal = new AbortController().signal;
let root: string;

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), "fbx-"));
});
afterEach(() => rm(root, { recursive: true, force: true }));

const manifest = (more: Record<string, unknown> = {}) =>
  JSON.stringify({ manifest_version: 3, name: "__MSG_title__", version: "1.0", ...more });

const store = (body: () => Buffer) => async () => new Response(new Uint8Array(body()));

test("a store package is verified, unpacked under its id and updated", async () => {
  let permissions = ["tabs", "storage"];
  const pack = () =>
    crx(
      zip({
        // Chrome's JSON files may carry comments.
        "manifest.json": `// built\n${manifest({
          default_locale: "en",
          permissions,
          content_scripts: [{ matches: ["*://*.github.com/*"], js: ["c.js"] }],
          action: { default_popup: "/popup.html" },
        })}`,
        "_locales/en/messages.json": '{"Title":{"message":"Octo"}}',
        "_metadata/verified_contents.json": "[]",
        "popup.html": "<h1>Hi</h1>",
      }),
    );
  const extensions = openExtensions(root, store(pack));
  const seen = await extensions.inspect(`https://chromewebstore.google.com/detail/x/${ID}`, signal);
  expect(seen).toMatchObject({ extension: { id: ID, name: "Octo" }, adaptable: true });
  expect(seen.extension.builds).toMatchObject([{ mode: "devtools", hasPopup: true }]);
  expect(seen.extension.builds[0]?.permissions).toEqual([
    { id: "sites", sites: ["*.github.com"] },
    { id: "tabs" },
  ]);
  expect(await extensions.list()).toEqual([]);

  await extensions.install(ID, signal, { modes: ["devtools"] });
  const path = join(root, "extensions", ID, "devtools");
  expect(existsSync(join(path, "_metadata"))).toBe(false);
  const written = JSON.parse(await readFile(join(path, "manifest.json"), "utf8"));
  expect(written.key).toBe(publicKey.toString("base64"));
  expect(written.incognito).toBe("split");

  permissions = ["tabs", "history"];
  const updated = await extensions.update(ID, signal);
  expect(updated.enabled).toBe(false);
  expect(updated.builds[0]?.addedPermissions).toEqual([{ id: "history" }]);
  const on = await extensions.enable(ID, true);
  expect(on.builds[0]?.addedPermissions).toBeUndefined();
  expect(on.builds[0]?.permissions).toContainEqual({ id: "history" });
  await extensions.remove(ID);
  expect(existsSync(join(root, "extensions", ID))).toBe(false);
});

test("more sites are something new, and the words stay one line each", () => {
  const of = (host_permissions: string[], permissions: string[] = []) =>
    permissionsOf({
      manifest_version: 3,
      name: "x",
      version: "1",
      host_permissions,
      permissions,
    });
  const hosts = (count: number) =>
    Array.from({ length: count }, (_, index) => `https://s${index}.test/*`);
  const one = of(hosts(1));
  expect(addedPermissions(of(hosts(2)), one)).toEqual(of(hosts(2)));
  expect(addedPermissions(one, of(hosts(2)))).toEqual([]);
  expect(addedPermissions(of(["<all_urls>"]), one)).toEqual([{ id: "sites" }]);
  expect(addedPermissions(one, of(["<all_urls>"]))).toEqual([]);
  expect(addedPermissions(of(hosts(10)), of(hosts(9)))).toHaveLength(1);
  expect(
    permissionWords(
      of(["file:///*"], ["webRequestBlocking", "declarativeNetRequest", "alarms", "constructor"]),
    ),
  ).toEqual([
    "Read and change data on files on this computer",
    "Block or change network requests",
    'Use "constructor"',
  ]);
});

test("a changed package, another id and a path out of the folder are refused", async () => {
  const good = crx(zip({ "manifest.json": manifest() }));
  const changed = Buffer.from(good);
  changed[changed.length - 30] = (changed[changed.length - 30] ?? 0) ^ 1;
  await expect(
    openExtensions(
      root,
      store(() => changed),
    ).install(ID, signal),
  ).rejects.toThrow("signature does not match");
  await expect(
    openExtensions(
      root,
      store(() => good),
    ).install("a".repeat(32), signal),
  ).rejects.toThrow("another extension");
  const escaping = crx(zip({ "manifest.json": manifest(), "../../out.js": "1" }));
  await expect(
    openExtensions(
      root,
      store(() => escaping),
    ).install(ID, signal),
  ).rejects.toThrow("Unsafe path");
  expect(existsSync(join(root, "out.js"))).toBe(false);
});

test("a Firefox add-on is checked against the store's hash and waits for a restart", async () => {
  const xpi = zip({
    "manifest.json": manifest({ browser_specific_settings: { gecko: { id: "a@b.test" } } }),
  });
  let hash = `sha256:${createHash("sha256").update(xpi).digest("hex")}`;
  const get = async (url: string) =>
    url.includes("browser-mappings")
      ? Response.json({ next: null, results: [] })
      : url.includes("/api/")
        ? Response.json({
            guid: "a@b.test",
            current_version: { file: { url: "https://store.test/a.xpi", hash } },
          })
        : new Response(new Uint8Array(xpi));
  const extensions = openExtensions(root, get);
  let restarts = 0;
  extensions.onRestartNeeded(() => (restarts += 1));
  expect(await extensions.firefoxPaths()).toEqual([]);
  const from = "https://addons.mozilla.org/en-US/firefox/addon/thing/";
  expect(await extensions.install(from, signal)).toMatchObject({
    builds: [{ mode: "browse", pending: true }],
  });
  expect(restarts).toBe(1);
  expect(await extensions.firefoxPaths()).toHaveLength(1);
  expect((await extensions.list())[0]?.builds[0]?.pending).toBe(false);
  hash = "sha256:00";
  await expect(extensions.install(from, signal)).rejects.toThrow("checksum");
});

const GECKO = "pair@b.test";

/** Both stores, one pair in Mozilla's list; a wrong `xpiHash` makes the Firefox build fail. */
function stores(xpiHash?: string) {
  const chrome = crx(zip({ "manifest.json": manifest({ permissions: ["tabs"] }) }));
  const xpi = zip({
    "manifest.json": manifest({ browser_specific_settings: { gecko: { id: GECKO } } }),
  });
  const hash = xpiHash ?? createHash("sha256").update(xpi).digest("hex");
  return async (url: string) => {
    if (url.includes("browser-mappings"))
      return Response.json({ next: null, results: [{ extension_id: ID, addon_guid: GECKO }] });
    if (url.includes("/api/"))
      return Response.json({
        guid: GECKO,
        current_version: { file: { url: "https://store.test/a.xpi", hash: `sha256:${hash}` } },
      });
    return new Response(new Uint8Array(url.includes("google.com") ? chrome : xpi));
  };
}

test("a pair from Mozilla's list is one item, from either store's address", async () => {
  const extensions = openExtensions(root, stores());
  const first = await extensions.install(ID, signal);
  expect(first.builds.map((build) => [build.mode, build.match])).toEqual([
    ["devtools", "original"],
    ["browse", "store"],
  ]);
  const again = await extensions.install("https://addons.mozilla.org/firefox/addon/x/", signal);
  expect(again.id).toBe(ID);
  expect(await extensions.list()).toHaveLength(1);
  expect(await extensions.firefoxPaths()).toEqual([join(root, "extensions", ID, "browse")]);
  await extensions.remove(ID);
  expect(await extensions.firefoxPaths()).toEqual([]);
});

test("a build that fails leaves the other one and says why", async () => {
  const installed = await openExtensions(root, stores("00")).install(ID, signal);
  expect(installed.builds.map((build) => build.mode)).toEqual(["devtools"]);
  expect(installed.failed?.[0]?.mode).toBe("browse");
  expect(installed.failed?.[0]?.reason).toContain("The downloaded add-on does not match");
});

test("a package without a pair is adapted, both ways", async () => {
  const folder = join(root, "plain");
  await mkdir(folder);
  await writeFile(
    join(folder, "manifest.json"),
    manifest({
      name: "Plain",
      update_url: "https://x.test",
      options_page: "o.html",
      background: { service_worker: "bg.js" },
    }),
  );
  const extensions = openExtensions(join(root, "p"));
  const { id } = await extensions.install(folder, signal, { modes: ["devtools"] });
  const both = await extensions.pair(id, "adapt", signal);
  expect(both.builds.map((build) => build.match)).toEqual(["adapted", "original"]);
  const read = async (mode: string) =>
    JSON.parse(await readFile(join(root, "p/extensions", id, mode, "manifest.json"), "utf8"));
  const fox = await read("browse");
  expect(fox.background).toEqual({ scripts: ["bg.js"] });
  expect(fox.browser_specific_settings.gecko.id).toBe(`${id}@adapted.flecten`);
  expect([fox.update_url, fox.incognito, fox.options_ui?.page]).toEqual([
    undefined,
    undefined,
    "o.html",
  ]);

  const old = join(root, "firefox-only");
  await mkdir(old);
  await writeFile(
    join(old, "manifest.json"),
    manifest({
      name: "Old",
      background: { scripts: ["a.js", "b.js"] },
      browser_specific_settings: { gecko: { id: "old@b.test" } },
    }),
  );
  const moved = await extensions.install(old, signal, { other: "adapt" });
  expect(moved.builds.map((build) => [build.mode, build.match])).toEqual([
    ["browse", "original"],
    ["devtools", "adapted"],
  ]);
  const worker = join(root, "p/extensions", moved.id, "devtools", "flecten-worker.js");
  expect(await readFile(worker, "utf8")).toBe('importScripts("/a.js", "/b.js");\n');
});

test("the tool asks with the permissions and keeps the person's folder", async () => {
  const folder = join(root, "mine");
  await mkdir(folder);
  const write = (permissions: string[]) =>
    writeFile(
      join(folder, "manifest.json"),
      JSON.stringify({ manifest_version: 3, name: "Mine", version: "1.0", permissions }),
    );
  await write(["cookies"]);
  const asked: string[] = [];
  let answer = "deny";
  const context = {
    sessionId: "s",
    cwd: root,
    signal,
    permissions: {
      check: () => ({ policy: "allow" }),
      decide: () => ({ policy: "ask", approvalId: "a", reason: "risk" }),
    },
    approvals: {
      wait: async (prompt: { request: { risks?: { detail: string }[] } }) => {
        asked.push(prompt.request.risks?.[0]?.detail ?? "");
        return { choice: answer, by: "user" };
      },
    },
  } as unknown as ToolContext;
  const extensions = openExtensions(join(root, "profile"));
  const [tool] = extensionTools({
    extensions,
    mode: () => "browse",
    openPage: async () => ({ ok: true, output: "page" }),
  });
  const run = (args: Record<string, unknown>) => tool?.execute(tool.schema.parse(args), context);

  // Without a certain pair nothing is installed, and the choices come back.
  const offered = await run({ operation: "install", from: "mine" });
  expect(offered?.output).toContain('other: "adapt"');
  expect(asked).toEqual([]);
  expect((await run({ operation: "install", from: "mine", browsers: "chrome" }))?.error).toContain(
    "did not approve",
  );
  expect(await extensions.list()).toEqual([]);
  answer = "allow_once";
  expect((await run({ operation: "install", from: "mine", other: "adapt" }))?.ok).toBe(true);
  expect(asked.at(-1)).toBe("Chrome and Firefox: Read and change cookies");
  const id = (await extensions.list())[0]?.id ?? "";
  expect((await run({ operation: "open", id }))?.error).toContain("devtools mode");

  // Only what is new is asked about when the folder is read again.
  const before = asked.length;
  await run({ operation: "reload", id });
  expect(asked.length).toBe(before);
  await write(["cookies", "history"]);
  await run({ operation: "reload", id });
  expect(asked.at(-1)).toBe("Read and change your browsing history");

  expect((await run({ operation: "remove", id }))?.output).toContain("Removed Mine");
  expect(existsSync(join(folder, "manifest.json"))).toBe(true);
});
