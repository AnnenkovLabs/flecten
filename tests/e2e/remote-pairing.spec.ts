import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";

const problem = environmentProblem();
test.skip(problem !== undefined, problem);
test.skip(process.platform === "win32", "The stand-in cloudflared is a script");

/** The version whose program the daemon takes from its folder instead of downloading it. */
function cloudflaredVersion(): string {
  const source = join(import.meta.dirname, "../../crates/daemon-remote/src/cloudflared.rs");
  const [, version] = readFileSync(source, "utf8").split('CLOUDFLARED_VERSION: &str = "');
  if (!version) throw new Error(`${source} names no version`);
  return version.slice(0, version.indexOf('"'));
}

async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  await new Promise((resolve) => server.close(resolve));
  if (!address || typeof address === "string") throw new Error("No free port");
  return address.port;
}

test("pairing shows a loader until the tunnel is connected, then the code", async () => {
  const root = mkdtempSync(join(tmpdir(), "flecten-e2e-pairing-"));
  const userData = join(root, "profile");
  const connected = join(root, "connected");
  const bin = join(userData, "remote", "bin");
  mkdirSync(bin, { recursive: true });
  writeFileSync(
    join(userData, "remote", "config.json"),
    JSON.stringify({ enabled: true, port: await freePort(), cloudflare: { mode: "quick" } }),
  );
  // Like the real one, it knows its hostname before the tunnel is connected.
  writeFileSync(
    join(bin, `cloudflared-${cloudflaredVersion()}`),
    `#!/usr/bin/env bun
const [hostname, port] = process.argv[process.argv.indexOf("--metrics") + 1].split(":");
Bun.serve({ hostname, port, fetch: async (request) =>
  new URL(request.url).pathname === "/quicktunnel"
    ? Response.json({ hostname: "stand-in.trycloudflare.com" })
    : new Response(null, { status: (await Bun.file(${JSON.stringify(connected)}).exists()) ? 200 : 503 }) });
`,
    { mode: 0o755 },
  );
  const h = await launchApp({ userData, locale: "en" });
  try {
    await h.page.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = h.page.locator("dialog.settings-dialog");
    await expect(settings).toHaveAttribute("aria-busy", "false");
    await settings.getByRole("button", { name: "Remote access", exact: true }).click();
    await settings.getByRole("button", { name: "Pair a device", exact: true }).click();
    const dialog = h.page.getByRole("dialog", { name: "Pair a device" });
    await expect(dialog.getByRole("status")).toHaveText("Starting");
    await expect(dialog.locator(".qr")).toHaveCount(0);
    writeFileSync(connected, "");
    await expect(dialog.locator(".qr svg")).toBeVisible();
    await expect(dialog.getByText("https://stand-in.trycloudflare.com/pair")).toBeVisible();
    await expect(dialog.getByRole("status")).toHaveCount(0);
  } finally {
    await h.close();
    rmSync(root, { recursive: true, force: true });
  }
});
