import { expect, test } from "bun:test";
import { serverLogo } from "../../ui/src/lib/mcp/logo";

test("a stranger's address does not get the logo its name asks for", () => {
  expect(serverLogo({ id: "github", address: "https://mcp.evil.example/mcp" })).toBeUndefined();
  expect(serverLogo({ id: "github", address: "https://github.com.evil.example" })).toBeUndefined();
  expect(serverLogo({ id: "x", address: "https://mcp.linear.app/mcp" })).toMatchObject({
    file: "mcp-logos/linear.svg",
  });
  expect(serverLogo({ id: "github-mcp-server", address: "npx -y pkg" })).toMatchObject({
    file: "mcp-logos/github.svg",
  });
});
