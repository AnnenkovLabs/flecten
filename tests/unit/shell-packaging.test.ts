import { afterAll, describe, expect, test } from "bun:test";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const require = createRequire(import.meta.url);
const { proxyCredentials } = require("../../shell/proxy-login.mjs");
const { installProblem } = require("../../shell/update-install-check.mjs");
const { registerLinkHandler } = require("../../shell/linux-desktop.mjs");
const { replaceOutdated } = require("../../shell/daemon-client.mjs");
const { messageCopy } = require("../../shell/dialog-copy.mjs");
const { matchUpdateInfo, validatedUpdateInfo } = require("../../shell/update-signature.mjs");

const root = mkdtempSync(join(tmpdir(), "flecten-packaging-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));

test("a proxy gets the password the environment has for it, and no other proxy does", () => {
  const env = { HTTPS_PROXY: "http://me:p%40ss@proxy.corp:3128" };
  const asked = { isProxy: true, host: "proxy.corp", port: 3128 };
  expect(proxyCredentials(asked, env)).toEqual(["me", "p@ss"]);
  expect(proxyCredentials({ ...asked, port: 8080 }, env)).toBeNull();
  expect(proxyCredentials({ ...asked, isProxy: false }, env)).toBeNull();
  expect(proxyCredentials(asked, { HTTP_PROXY: "proxy.corp:3128" })).toBeNull();
  expect(proxyCredentials(asked, { http_proxy: "me:secret@proxy.corp:3128" })).toEqual([
    "me",
    "secret",
  ]);
});

test("the signed block map size survives, and a manifest without one still matches", () => {
  const file = {
    url: "Flecten-linux-x86_64.AppImage",
    size: 1000,
    sha512: Buffer.alloc(64).toString("base64"),
  };
  const full = validatedUpdateInfo({ version: "1.0.0", files: [{ ...file, blockMapSize: 20 }] });
  expect(full.files[0].blockMapSize).toBe(20);
  const old = validatedUpdateInfo({ version: "1.0.0", files: [file] });
  expect(matchUpdateInfo(full, old).files[0]).not.toHaveProperty("blockMapSize");
  expect(() =>
    validatedUpdateInfo({ version: "1.0.0", files: [{ ...file, blockMapSize: 1000 }] }),
  ).toThrow();
});

describe.skipIf(process.platform === "win32")("an AppImage", () => {
  test("is not replaced where the new file cannot go", () => {
    const folder = join(root, "apps");
    const appImage = join(folder, "Flecten.AppImage");
    const installer = join(root, "update.AppImage");
    mkdirSync(folder);
    writeFileSync(installer, "0123456789");
    const check = (free: number, device: number) =>
      installProblem({
        platform: "linux",
        appImage,
        installer,
        stat: (path: string) => (path === folder ? { dev: device } : statSync(path)),
        statfs: () => ({ bavail: free, bsize: 1 }),
      });
    const own = statSync(installer).dev;
    expect(check(0, own)).toBeNull();
    expect(check(9, own + 1)).toBe("updateNoRoom");
    expect(check(10, own + 1)).toBeNull();
    // root writes everywhere.
    if (process.getuid?.() !== 0) {
      chmodSync(folder, 0o500);
      expect(check(10, own)).toBe("updateNotWritable");
      chmodSync(folder, 0o700);
    }
  });

  test("handles its links unless another program does", async () => {
    const dataHome = join(root, "share");
    const file = join(dataHome, "applications", "flecten-link.desktop");
    let current = "";
    const calls: string[][] = [];
    const run = async (args: string[]) => {
      if (args[0] === "query") return `${current}\n`;
      calls.push(args);
      current = args[1] ?? "";
      return "";
    };
    await registerLinkHandler({ appImage: "/home/me/My Apps/100%.AppImage", dataHome, run });
    expect(readFileSync(file, "utf8")).toContain('Exec="/home/me/My Apps/100%%.AppImage" %u\n');
    await registerLinkHandler({ appImage: "/opt/Flecten.AppImage", dataHome, run });
    expect(readFileSync(file, "utf8")).toContain('Exec="/opt/Flecten.AppImage" %u\n');
    expect(calls).toEqual([["default", "flecten-link.desktop", "x-scheme-handler/flecten"]]);
    current = "other.desktop";
    expect(await registerLinkHandler({ appImage: "/x.AppImage", dataHome, run })).toBe(false);
    expect(readFileSync(file, "utf8")).toContain("/opt/Flecten.AppImage");
  });
});

describe("a daemon of another protocol", () => {
  const record = { url: "http://127.0.0.1:9", token: "t", pid: 1, epoch: "e" };

  test("that works is left alone and said so in plain words", async () => {
    const asked: string[] = [];
    const fetch = async (url: string) => {
      asked.push(new URL(url).pathname);
      return Response.json({ code: "command_refused", detail: "busy" }, { status: 409 });
    };
    await expect(
      replaceOutdated("/nowhere", { record, older: true }, { deps: { fetch } }),
    ).rejects.toThrow(messageCopy("en").hostBusy);
    expect(asked).toEqual(["/v1/restart"]);
  });

  test("that is newer than the app is never restarted", async () => {
    const fetch = async () => {
      throw new Error("asked");
    };
    await expect(
      replaceOutdated(
        "/nowhere",
        { record, older: false },
        { copy: messageCopy("ru"), deps: { fetch } },
      ),
    ).rejects.toThrow(messageCopy("ru").hostIncompatible);
  });
});

describe.skipIf(process.platform === "win32")("another computer over ssh", () => {
  test("asks a daemon of an older version to restart on every connect, until it does", async () => {
    const home = join(root, "home");
    const own = join(home, ".local/share/flecten/agent");
    mkdirSync(own, { recursive: true });
    const log = join(root, "asked.log");
    writeFileSync(join(own, "version"), "2.0.0\n");
    // A daemon that refuses the restart while it works.
    writeFileSync(
      join(own, "flecten-agent"),
      `#!/bin/sh
echo "$2" >>"${log}"
case "$2" in
  status) echo "flectend $RUNNING (protocol 1) pid 1 at x" ;;
  restart) exit 1 ;;
  remote) echo ready ;;
esac
`,
      { mode: 0o755 },
    );
    const connect = (running: string) => {
      writeFileSync(log, "");
      const done = Bun.spawnSync(
        ["sh", resolve(import.meta.dir, "../../install/computer.sh"), "2.0.0", "1", "0"],
        {
          env: {
            PATH: process.env.PATH ?? "",
            HOME: home,
            XDG_CONFIG_HOME: join(home, ".config"),
            RUNNING: running,
          },
        },
      );
      expect(done.exitCode).toBe(0);
      return readFileSync(log, "utf8").trim().split("\n");
    };
    expect(connect("1.0.0")).toEqual(["status", "restart", "remote"]);
    expect(connect("1.0.0")).toEqual(["status", "restart", "remote"]);
    expect(connect("2.0.0")).toEqual(["status", "remote"]);
  });
});
