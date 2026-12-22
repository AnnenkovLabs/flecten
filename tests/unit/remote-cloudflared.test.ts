import { expect, spyOn, test } from "bun:test";
import { constants } from "node:fs";
import { access, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CLOUDFLARED_VERSION, resolveCloudflared } from "../../src/daemon/remote/cloudflared";

test("installs a matching cloudflared download and discards a mismatching one", async () => {
  const root = await mkdtemp(join(tmpdir(), "flecten-cloudflared-"));
  const content = "test cloudflared binary";
  const asset = "cloudflared-test";
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch: (request) =>
      new URL(request.url).pathname === `/${CLOUDFLARED_VERSION}/${asset}`
        ? new Response(content)
        : new Response(null, { status: 404 }),
  });
  const which = spyOn(Bun, "which").mockReturnValue(null);
  try {
    const platform = `${process.platform}-${process.arch}`;
    const name = `cloudflared-${CLOUDFLARED_VERSION}${process.platform === "win32" ? ".exe" : ""}`;
    const matching = join(root, "matching");
    const mismatching = join(root, "mismatching");
    const sha256 = new Bun.CryptoHasher("sha256").update(content).digest("hex");
    const signal = new AbortController().signal;
    const base = server.url.origin;

    const binary = join(matching, "remote", "bin", name);
    expect(
      await resolveCloudflared(matching, signal, base, { [platform]: { asset, sha256 } }),
    ).toBe(binary);
    expect(await Bun.file(binary).text()).toBe(content);
    await access(binary, constants.X_OK);

    await expect(
      resolveCloudflared(mismatching, signal, base, {
        [platform]: { asset, sha256: "0".repeat(64) },
      }),
    ).rejects.toThrow("SHA-256 mismatch");
    expect(await readdir(join(mismatching, "remote", "bin"))).toEqual([]);
  } finally {
    which.mockRestore();
    await server.stop(true);
    await rm(root, { recursive: true, force: true });
  }
});
