import { expect, test } from "bun:test";
import { parseMcpServerConfig } from "../../src/mcp/config";
import { connectMcpServers } from "../../src/mcp/session";

test("does not send credentials to a redirected origin under Bun fetch", async () => {
  let received = 0;
  const destination = Bun.serve({
    port: 0,
    fetch() {
      received += 1;
      return new Response(null, { status: 202 });
    },
  });
  const source = Bun.serve({ port: 0, fetch: () => Response.redirect(destination.url, 307) });
  const runtime = await connectMcpServers(
    {
      remote: parseMcpServerConfig({
        url: source.url.href,
        headers: { "x-custom-secret": "fixture-only-key" },
      }),
    },
    ".",
    { health: { maxAttempts: 1 } },
  );
  try {
    expect(received).toBe(0);
    expect(runtime.statuses[0]?.state).not.toBe("ready");
    expect(runtime.statuses[0]?.error).toContain("redirect");
  } finally {
    await runtime.close();
    source.stop(true);
    destination.stop(true);
  }
});
