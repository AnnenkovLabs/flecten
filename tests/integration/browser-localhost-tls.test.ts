import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

const openssl = Bun.which("openssl");

describe.skipIf(!chrome || !openssl)("a self-signed certificate on localhost", () => {
  let folder: string;
  let server: ReturnType<typeof Bun.serve>;
  let browser: TestBrowserHost;

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "flb-tls-"));
    const key = join(folder, "key.pem");
    const cert = join(folder, "cert.pem");
    const made = Bun.spawn(
      [openssl ?? "", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2"].concat(
        ["-keyout", key, "-out", cert, "-subj", "/CN=localhost"],
        ["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1"],
      ),
      { stdout: "ignore", stderr: "ignore" },
    );
    expect(await made.exited).toBe(0);
    server = Bun.serve({
      port: 0,
      tls: { key: Bun.file(key), cert: Bun.file(cert) },
      fetch: () =>
        new Response("<title>Secure</title>", { headers: { "content-type": "text/html" } }),
    });
    browser = await browserHost({
      // Without Camoufox a browser of browse mode is Chrome.
      engine: ({ kind }) => {
        if (kind === "camoufox") throw new Error("none here");
        return { path: chrome, addons: [], extensions: [] };
      },
    });
  });
  afterAll(async () => {
    await browser.close();
    server.stop(true);
    await rm(folder, { recursive: true, force: true });
  });

  test("opens in devtools mode, and not in browse mode", async () => {
    const title = async (sessionId: string, mode: "devtools" | "browse") => {
      await browser.open(sessionId, undefined, { mode });
      const page = browser.host.session(sessionId)?.active()?.page;
      return page?.goto(`https://localhost:${server.port}/`).then(() => page.title());
    };
    expect(await title("build", "devtools")).toBe("Secure");
    // Not `.rejects`: it blocks the loop that carries the messages between host and test.
    const refused = await title("read", "browse").then(String, (error: Error) => error.message);
    expect(refused).toContain("ERR_CERT_AUTHORITY_INVALID");
  }, 60_000);
});
