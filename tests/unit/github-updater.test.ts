import { afterEach, describe, expect, test } from "bun:test";
import { createHash, generateKeyPairSync } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const require = createRequire(import.meta.url);
const { createUpdater } = require("../../shell/updater.mjs");
const {
  latestRelease,
  MAX_GITHUB_RELEASES_BYTES,
  RELEASES_PAGE_SIZE,
} = require("../../shell/github-update-provider.mjs");
const { MAX_SIGNED_METADATA_BYTES } = require("../../shell/update-signature.mjs");
const { AppImageUpdater } = require("electron-updater/out/AppImageUpdater.js");
const { ElectronHttpExecutor } = require("electron-updater/out/electronHttpExecutor.js");
const { NodeHttpExecutor } = require("builder-util/out/nodeHttpExecutor.js");
const { signUpdateManifests } = require("../../scripts/sign-update-manifests.mjs");

const MANUAL_SETTINGS = {
  channel: "stable",
  autoCheck: false,
  autoDownload: false,
  installOnQuit: false,
};
const OWNER = "testowner";
const REPO = "testrepo";

const cleanups: Array<() => Promise<unknown>> = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function waitForState(
  app: { state(): { state: string } },
  state: string,
  timeoutMs = 5000,
): Promise<{ state: string }> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const current = app.state();
    if (current.state === state || current.state === "error") return current;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  return app.state();
}

async function signedChannel(
  cwd: string,
  name: string,
  version: string,
  artifact: string,
  bytes: Buffer<ArrayBuffer>,
  privatePem: string,
  publicPem: string,
) {
  const dir = join(cwd, `sign-${name}-${version}`);
  await mkdir(dir);
  const info = {
    version,
    files: [
      {
        url: artifact,
        size: bytes.length,
        sha512: createHash("sha512").update(bytes).digest("base64"),
      },
    ],
  };
  await writeFile(join(dir, artifact), bytes);
  await writeFile(join(dir, `${name}.yml`), JSON.stringify(info));
  await signUpdateManifests({
    directory: dir,
    privateKey: privatePem,
    publicKey: publicPem,
    version,
  });
  const signed = JSON.parse(await readFile(join(dir, `${name}.signed.json`), "utf8"));
  return { info, signed, artifact, bytes };
}

async function fixture(currentVersion = "1.0.0") {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-github-update-"));
  cleanups.push(() => rm(cwd, { recursive: true, force: true }));
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const privatePem = privateKey.export({ type: "pkcs8", format: "pem" }).toString();
  const publicPem = publicKey.export({ type: "spki", format: "pem" }).toString();
  const archSuffix = process.arch === "x64" ? "" : `-${process.arch}`;
  const stableChannel = `latest-linux${archSuffix}`;
  const betaChannel = `beta-linux${archSuffix}`;
  const [stable, beta, old] = await Promise.all([
    signedChannel(
      cwd,
      stableChannel,
      "2.0.0",
      "Flecten-2.0.0-linux.AppImage",
      Buffer.from("stable release artifact"),
      privatePem,
      publicPem,
    ),
    signedChannel(
      cwd,
      betaChannel,
      "2.1.0-beta.1",
      "Flecten-2.1.0-beta.1-linux.AppImage",
      Buffer.from("beta release artifact"),
      privatePem,
      publicPem,
    ),
    signedChannel(
      cwd,
      stableChannel,
      "1.5.0",
      "Flecten-1.5.0-linux.AppImage",
      Buffer.from("old release artifact"),
      privatePem,
      publicPem,
    ),
  ]);

  const paths: string[] = [];
  const queries: string[] = [];
  const ifNoneMatch: Array<string | null> = [];
  const state = {
    stableSigned: stable.signed as unknown,
    releases: [] as Array<Record<string, unknown>>,
    etag: null as string | null,
    rateLimited: false,
  };
  const jsonWithEtag = (request: Request, body: unknown) => {
    ifNoneMatch.push(request.headers.get("if-none-match"));
    if (state.etag && request.headers.get("if-none-match") === state.etag) {
      return new Response(null, { status: 304 });
    }
    if (state.etag) return Response.json(body, { headers: { etag: state.etag } });
    return Response.json(body);
  };
  const rateLimitResponse = () =>
    new Response('{"message":"API rate limit exceeded"}', {
      status: 403,
      headers: { "x-ratelimit-remaining": "0" },
    });
  const server = Bun.serve({
    port: 0,
    fetch(request) {
      const url = new URL(request.url);
      const path = url.pathname;
      paths.push(path);
      if (path === `/repos/${OWNER}/${REPO}/releases/latest`) {
        if (state.rateLimited) return rateLimitResponse();
        const candidates = state.releases.filter(
          (entry) => entry.draft === false && entry.prerelease === false,
        );
        if (candidates.length === 0) return new Response("missing", { status: 404 });
        const newest = candidates.reduce((best, entry) =>
          Date.parse(String(entry.published_at)) > Date.parse(String(best.published_at))
            ? entry
            : best,
        );
        return jsonWithEtag(request, newest);
      }
      if (path === `/repos/${OWNER}/${REPO}/releases`) {
        if (state.rateLimited) return rateLimitResponse();
        queries.push(url.search);
        const perPage = Number(url.searchParams.get("per_page") ?? "30");
        const page = Number(url.searchParams.get("page") ?? "1");
        return jsonWithEtag(request, state.releases.slice((page - 1) * perPage, page * perPage));
      }
      const download = path.match(/^\/download\/([^/]+)\/([^/]+)$/);
      if (download) {
        const [, tag, name] = download;
        const channel = tag === "v2.1.0-beta.1" ? beta : tag === "v1.5.0" ? old : stable;
        const prefix = tag === "v2.1.0-beta.1" ? betaChannel : stableChannel;
        if (name === channel.artifact) return new Response(channel.bytes);
        if (name === `${prefix}.yml`) return Response.json(channel.info);
        if (name === `${prefix}.signed.json`) {
          return Response.json(tag === "v2.1.0-beta.1" ? beta.signed : state.stableSigned);
        }
      }
      return new Response("missing", { status: 404 });
    },
  });
  cleanups.push(async () => {
    server.stop(true);
  });
  const base = `http://127.0.0.1:${server.port}`;
  const release = (
    tag: string,
    publishedAt: string | null,
    names: string[],
    flags: { draft?: boolean; prerelease?: boolean; body?: string } = {},
  ) => ({
    tag_name: tag,
    draft: flags.draft ?? false,
    prerelease: flags.prerelease ?? false,
    published_at: publishedAt,
    ...(flags.body === undefined ? {} : { body: flags.body }),
    assets: names.map((name) => ({
      name,
      browser_download_url: `${base}/download/${tag}/${name}`,
    })),
  });
  const betaAssets = [`${betaChannel}.yml`, `${betaChannel}.signed.json`, beta.artifact];
  const stableAssets = [`${stableChannel}.yml`, `${stableChannel}.signed.json`, stable.artifact];
  state.releases = [
    release("v2.1.0-beta.1", "2026-11-10T10:00:00Z", betaAssets, { prerelease: true }),
    release("v9.9.9", "2026-11-12T10:00:00Z", [], { draft: true }),
    release("v2.0.0", "2026-11-09T10:00:00Z", stableAssets),
    release("v1.5.0", "2026-11-01T10:00:00Z", [
      `${stableChannel}.yml`,
      `${stableChannel}.signed.json`,
      old.artifact,
    ]),
  ];

  await mkdir(join(cwd, "cache"));
  await writeFile(join(cwd, "app-update.yml"), "updaterCacheDirName: test\n");
  const oldAppImage = process.env.APPIMAGE;
  process.env.APPIMAGE = join(cwd, "current.AppImage");
  cleanups.push(async () => {
    if (oldAppImage === undefined) delete process.env.APPIMAGE;
    else process.env.APPIMAGE = oldAppImage;
  });
  const updater = new AppImageUpdater(null, {
    version: currentVersion,
    name: "Flecten test",
    isPackaged: true,
    userDataPath: cwd,
    baseCachePath: join(cwd, "cache"),
    appUpdateConfigPath: join(cwd, "app-update.yml"),
    whenReady: async () => undefined,
    onQuit: () => undefined,
  });
  const executor = new ElectronHttpExecutor();
  executor.createRequest = NodeHttpExecutor.prototype.createRequest;
  updater.httpExecutor = executor;
  updater._testOnlyOptions = { platform: "linux" };
  // Where the download of the difference fails, AppImageUpdater falls back to the full one only on
  // Linux, the one system that has AppImages.
  if (process.platform !== "linux") updater.disableDifferentialDownload = true;
  updater.logger = { info() {}, warn() {}, error() {}, debug() {} };
  updater.quitAndInstall = () => undefined;
  updater.install = () => true;
  const controller = (
    settings: Partial<typeof MANUAL_SETTINGS> = MANUAL_SETTINGS,
    key = publicPem,
    fetcher?: (...args: Parameters<typeof fetch>) => ReturnType<typeof fetch>,
  ) =>
    createUpdater(
      {
        source: { kind: "github", owner: OWNER, repo: REPO },
        emit: () => undefined,
        settings,
      },
      { updater, publicKey: key, githubApiRoot: base, ...(fetcher ? { fetch: fetcher } : {}) },
    );
  return {
    paths,
    queries,
    ifNoneMatch,
    state,
    stable,
    beta,
    stableChannel,
    betaChannel,
    betaAssets,
    stableAssets,
    release,
    controller,
    updater,
    releases: state.releases,
  };
}

describe("latestRelease selection", () => {
  const release = (
    tag: string,
    publishedAt: number,
    flags: { draft?: boolean; prerelease?: boolean } = {},
  ) => ({
    tag,
    publishedAt,
    draft: flags.draft ?? false,
    prerelease: flags.prerelease ?? false,
    assets: [],
  });

  test("newest published wins, drafts never count, stable skips prereleases", () => {
    const releases = [
      release("old", 100),
      release("draft", 400, { draft: true }),
      release("pre", 300, { prerelease: true }),
      release("new", 200),
    ];
    expect(latestRelease(releases, false)?.tag).toBe("new");
    expect(latestRelease(releases, true)?.tag).toBe("pre");
    expect(latestRelease([release("draft", 1, { draft: true })], true)).toBeNull();
    expect(latestRelease([], false)).toBeNull();
  });
});

describe("GitHub releases update source", () => {
  test("stable uses releases/latest, skips drafts and prereleases, and verifies bytes", async () => {
    const f = await fixture();
    const app = f.controller({
      channel: "stable",
      autoCheck: false,
      autoDownload: true,
      installOnQuit: false,
    });
    await app.check();
    const result = await waitForState(app, "downloaded");
    expect(result.state).toBe("downloaded");
    expect((result as { version?: string }).version).toBe("2.0.0");
    expect(f.paths).toContain(`/repos/${OWNER}/${REPO}/releases/latest`);
    expect(f.paths).not.toContain(`/repos/${OWNER}/${REPO}/releases`);
    expect(f.paths).toContain(`/download/v2.0.0/${f.stable.artifact}`);
    expect(
      f.paths.some(
        (path) =>
          path.includes("v9.9.9") || path.includes("v2.1.0-beta.1") || path.includes("v1.5.0"),
      ),
    ).toBe(false);
    expect(await readFile(f.updater.installerPath)).toEqual(f.stable.bytes);
  });

  test("beta channel takes the newest prerelease using a small page size", async () => {
    const f = await fixture();
    const app = f.controller();
    app.apply({
      source: { kind: "github", owner: OWNER, repo: REPO },
      settings: { ...MANUAL_SETTINGS, channel: "beta" },
    });
    const result = await app.check();
    expect(result.state).toBe("available");
    expect(result.version).toBe("2.1.0-beta.1");
    expect(f.queries).toContain(`?per_page=${RELEASES_PAGE_SIZE}&page=1`);
    expect(f.paths).toContain(`/download/v2.1.0-beta.1/${f.betaChannel}.signed.json`);
  });

  test("large release histories succeed with bounded paging and reuse ETag", async () => {
    const f = await fixture();
    const bigNotes = "x".repeat(40_000);
    f.state.etag = '"releases-v2.1"';
    f.state.releases = [
      f.release("v2.1.0-beta.1", "2026-12-09T14:00:00Z", f.betaAssets, {
        prerelease: true,
        body: bigNotes,
      }),
      ...Array.from({ length: 20 }, (_, i) => {
        const day = String(20 - i).padStart(2, "0");
        return f.release(`v0.1.${20 - i}`, `2026-11-${day}T00:00:00Z`, [], {
          prerelease: true,
          body: bigNotes,
        });
      }),
    ];
    expect(Buffer.byteLength(JSON.stringify(f.state.releases))).toBeGreaterThan(
      MAX_SIGNED_METADATA_BYTES * 2,
    );
    const app = f.controller({ ...MANUAL_SETTINGS, channel: "beta" });
    expect((await app.check()).version).toBe("2.1.0-beta.1");
    expect((await app.check()).version).toBe("2.1.0-beta.1");
    expect(f.ifNoneMatch).toEqual([null, '"releases-v2.1"']);
    app.dispose();
  });

  test("beta paginates past draft releases with null publish dates", async () => {
    const f = await fixture();
    f.state.releases = [
      ...Array.from({ length: RELEASES_PAGE_SIZE }, (_, i) =>
        f.release(`v9.0.${i}`, null, [], { draft: true }),
      ),
      f.release("v2.1.0-beta.1", "2026-12-09T14:00:00Z", f.betaAssets, { prerelease: true }),
    ];
    const app = f.controller({ ...MANUAL_SETTINGS, channel: "beta" });
    expect((await app.check()).version).toBe("2.1.0-beta.1");
    expect(f.queries).toEqual([
      `?per_page=${RELEASES_PAGE_SIZE}&page=1`,
      `?per_page=${RELEASES_PAGE_SIZE}&page=2`,
    ]);
    app.dispose();
  });

  test("oversized beta page falls back to one release before rejecting huge payloads", async () => {
    const f = await fixture();
    const hugeBody = "x".repeat(Math.floor(MAX_GITHUB_RELEASES_BYTES / 3));
    f.state.releases = [
      f.release("v2.1.0-beta.1", "2026-12-09T14:00:00Z", f.betaAssets, {
        prerelease: true,
        body: hugeBody,
      }),
      ...Array.from({ length: RELEASES_PAGE_SIZE }, (_, i) =>
        f.release(`v0.2.${i}`, "2026-11-01T00:00:00Z", [], { prerelease: true, body: hugeBody }),
      ),
    ];
    const app = f.controller({ ...MANUAL_SETTINGS, channel: "beta" });
    expect((await app.check()).version).toBe("2.1.0-beta.1");
    expect(f.queries).toEqual([`?per_page=${RELEASES_PAGE_SIZE}&page=1`, "?per_page=1&page=1"]);
    f.state.releases = [
      f.release("v2.1.0-beta.1", "2026-12-09T14:00:00Z", f.betaAssets, {
        prerelease: true,
        body: "x".repeat(MAX_GITHUB_RELEASES_BYTES + 1024),
      }),
    ];
    const tooLarge = await app.check();
    expect(tooLarge.state).toBe("error");
    expect(tooLarge.message).toContain("too large");
    app.dispose();
  });

  test("beta upgrades to a newer stable release using default channel metadata", async () => {
    const f = await fixture();
    f.state.releases = [f.release("v2.0.0", "2026-12-10T10:00:00Z", f.stableAssets)];
    const app = f.controller({ ...MANUAL_SETTINGS, channel: "beta" });
    const result = await app.check();
    expect(result.state).toBe("available");
    expect(result.version).toBe("2.0.0");
    expect(f.paths).toContain(`/download/v2.0.0/${f.stableChannel}.signed.json`);
    app.dispose();
  });

  test("the default Alpha channel downloads a verified prerelease in the background", async () => {
    const f = await fixture();
    const app = f.controller({ autoCheck: false, autoDownload: true, installOnQuit: true });
    await app.check();
    expect((await waitForState(app, "downloaded")).state).toBe("downloaded");
    expect(f.updater.channel).toBe("beta");
    expect(f.paths).toContain(`/download/v2.1.0-beta.1/${f.betaChannel}.signed.json`);
    expect(await readFile(f.updater.installerPath)).toEqual(f.beta.bytes);
    expect(f.updater.autoInstallOnAppQuit).toBe(true);
    app.dispose();
  });

  test("channel selection never downloads a signed release older than the installed app", async () => {
    const f = await fixture("3.0.0");
    const app = f.controller();
    for (const channel of ["stable", "beta", "stable"]) {
      app.apply({
        source: { kind: "github", owner: OWNER, repo: REPO },
        settings: { ...MANUAL_SETTINGS, channel, autoDownload: true },
      });
      expect((await app.check()).state).toBe("idle");
      expect(f.updater.allowDowngrade).toBe(false);
    }
    expect(f.paths.some((path) => path.endsWith(".AppImage"))).toBe(false);
    app.dispose();
  });

  test("a tampered signed manifest blocks the release before any artifact download", async () => {
    const f = await fixture();
    f.state.stableSigned = {};
    const app = f.controller();
    expect((await app.check()).state).toBe("error");
    expect(f.paths.some((path) => path.endsWith(".AppImage"))).toBe(false);
  });

  test("the newest release without channel metadata is an explicit error", async () => {
    const f = await fixture();
    const newest = f.releases.find((release) => release.tag_name === "v2.0.0") as {
      assets: Array<{ name: string }>;
    };
    newest.assets = newest.assets.filter((asset) => !asset.name.endsWith(".yml"));
    const app = f.controller();
    const result = await app.check();
    expect(result.state).toBe("error");
    expect(result.message).toContain(f.stableChannel);
  });

  test("no published stable releases settles idle while API rate limits report an error", async () => {
    const f = await fixture();
    f.state.releases = f.state.releases.filter(
      (release) => release.prerelease === true || release.draft === true,
    );
    const app = f.controller();
    const missing = await app.check();
    expect(missing.state).toBe("idle");
    expect(f.paths.some((path) => path.endsWith(".AppImage"))).toBe(false);
    f.state.rateLimited = true;
    const limited = await app.check();
    expect(limited.state).toBe("error");
    expect(limited.message).toContain("rate limit");
    app.dispose();
  });

  test("github updater forwards custom fetch dependency for API and manifest requests", async () => {
    const f = await fixture();
    let seenUrls = 0;
    const app = f.controller(MANUAL_SETTINGS, undefined, (input, init) => {
      seenUrls += 1;
      return fetch(input, init);
    });
    expect((await app.check()).state).toBe("available");
    expect(seenUrls).toBeGreaterThanOrEqual(3);
    app.dispose();
  });
});
