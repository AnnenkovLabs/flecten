import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { BrowserPrivacySchema } from "../../shared/browser-library";
import { placeholders, showPlaceholders } from "../../shared/browser-placeholders";
import { openPrivateData, type PrivateSources } from "../../src/browser/private-data";
import { hideSecrets } from "../../src/browser/private-data/secrets";
import { detectSandbox, runSandboxed } from "../../src/security/os-sandbox";
import { SandboxPolicy } from "../../src/security/sandbox";
import { canReadSearchPath } from "../../src/tools/util/read-permission";

const contacts = [
  {
    id: "1",
    label: "Home",
    fields: { "given-name": "Marta", "address-level2": "Lviv", tel: "+380 44 111 22 33" },
    emails: ["marta@example.org"],
    phones: ["+380 50 444 55 66"],
  },
];
const logins = [
  { id: "a", sites: ["github.com"], username: "octo-marta", createdAt: 1 },
  { id: "b", sites: ["github.com"], username: "work-marta", createdAt: 2 },
];
const sources: PrivateSources = {
  privacy: { get: async () => BrowserPrivacySchema.parse({}) },
  contacts: { list: async () => contacts },
  logins: { list: async () => logins },
};

describe("private data", () => {
  test("hides by the settings, on whole words, and fills back", async () => {
    const data = openPrivateData(sources);
    const page = {
      text: "Hi OCTO-MARTA of Lviv, marta@example.org, Martabella, +380 44 111 22 33",
      image: { mediaType: "image/png", data: "Lviv" },
    };
    const hidden = await data.hide(page);
    // Emails stay visible by default; usernames and contacts do not.
    expect(hidden.text).toBe(
      "Hi [[username:github.com]] of [[home.address-level2]], marta@example.org, Martabella, [[home.tel]]",
    );
    expect(hidden.image.data).toBe("Lviv");
    expect(
      await data.fill({ value: "[[username:github.com:2]] [[email:1]] [[home.tel:2]] [[Wiki]]" }),
    ).toEqual({ value: "work-marta marta@example.org +380 50 444 55 66 [[Wiki]]" });
    expect(await data.names()).toContain("[[home.given-name]]");
    expect(await data.names()).not.toContain("[[username:github.com]]");
    await expect(data.fill("[[password:github.com]]", { host: "evil.example" })).rejects.toThrow(
      "browser_login",
    );
    await expect(data.fill("[[username:nowhere.example]]")).rejects.toThrow("There is no");
    expect(
      showPlaceholders("I used [[username:github.com]].", placeholders(logins, contacts)),
    ).toBe("I used octo-marta.");
  });

  test("a used secret leaves no request, in any form", () => {
    const request = () => {
      const password = 'p@ss "w/rd"&1';
      return {
        password,
        messages: [
          password,
          encodeURIComponent(password),
          new URLSearchParams({ p: password }).toString(),
          JSON.stringify({ password }),
          JSON.stringify(JSON.stringify({ password })),
          Buffer.from(password).toString("base64"),
          ...["a", "ab", "abc"].map((user) => `Basic ${btoa(`${user}:${password}`)}`),
          "code 481516, order 14815162",
        ],
      };
    };
    const before = request();
    // Other files of this run may have used secrets of their own.
    expect(hideSecrets(before)).toEqual(before);
    const data = openPrivateData(sources);
    data.usedSecret("github.com", before.password);
    data.usedSecret("github.com", "481516", "code");
    const out = hideSecrets(request().messages);
    for (const text of out.slice(0, 9)) {
      expect(text).toContain("[[password:github.com]]");
      expect(text).not.toContain("w/rd");
      expect(text).not.toContain("w%2Frd");
    }
    expect(out[9]).toBe("code [[code:github.com]], order 14815162");
  });
});

describe("the vault is out of the agent's reach", () => {
  const previous = process.env.FLECTEN_PROFILE;
  const made: string[] = [];
  afterEach(async () => {
    if (previous === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = previous;
    for (const path of made.splice(0)) await rm(path, { recursive: true, force: true });
  });

  test("read tools and bash are refused", async () => {
    const root = await realpath(await mkdtemp(join(tmpdir(), "vault-reach-")));
    made.push(root);
    process.env.FLECTEN_PROFILE = join(root, "profile");
    const vault = join(root, "profile", "browser", "vault.json");
    await mkdir(join(root, "profile", "browser"), { recursive: true });
    await writeFile(vault, "vault-bytes");
    const plain = join(root, "plain.txt");
    await writeFile(plain, "plain-bytes");
    // The whole scratch folder is the workspace, so only the browser rule can refuse.
    const sandbox = new SandboxPolicy({ workspaceRoot: root });
    expect((await sandbox.checkRead(vault)).allowed).toBe(false);
    expect((await sandbox.checkRead("~/.flecten/browser/vault.json")).reason).toContain(
      "protected path",
    );
    expect(
      await canReadSearchPath(
        { cwd: root, sandbox, signal: new AbortController().signal },
        vault,
        "read",
      ),
    ).toBe(false);
    const detection = detectSandbox();
    if (detection.kind === "none") return;
    const run = await runSandboxed({
      workspaceRoot: root,
      cwd: root,
      command: "cat",
      args: [plain, vault],
      allowNetwork: false,
      timeoutMs: 20_000,
      detection,
    });
    expect(run.supported).toBe(true);
    expect(run.output).toContain("plain-bytes");
    expect(JSON.stringify(run)).not.toContain("vault-bytes");
  });
});
