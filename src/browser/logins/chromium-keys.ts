import { createDecipheriv, pbkdf2Sync } from "node:crypto";
import { dpapi } from "./dpapi";
import type { Host } from "./host";
import type { Browser } from "./locations";
import { readLocalState } from "./sources";

/** Tries the keys this browser may have used; `accept` says whether a plaintext makes sense. */
export type Decrypt = <T>(
  blob: Uint8Array,
  accept: (plain: Buffer) => T | undefined,
) => Promise<T | undefined>;

/** A keychain prompt waits for the person. */
const PROMPT_MS = 120_000;
const derive = (password: string, iterations: number) =>
  pbkdf2Sync(password, "saltysalt", iterations, 16, "sha1");

const line = (text: string | undefined) => (text?.endsWith("\n") ? text.slice(0, -1) : text);

function cbc(key: Buffer, data: Uint8Array): Buffer | undefined {
  try {
    const decipher = createDecipheriv("aes-128-cbc", key, Buffer.alloc(16, " "));
    return Buffer.concat([decipher.update(data), decipher.final()]);
  } catch {
    return undefined;
  }
}

function gcm(key: Buffer, data: Uint8Array): Buffer | undefined {
  try {
    const decipher = createDecipheriv("aes-256-gcm", key, data.subarray(0, 12));
    decipher.setAuthTag(data.subarray(-16));
    return Buffer.concat([decipher.update(data.subarray(12, -16)), decipher.final()]);
  } catch {
    return undefined;
  }
}

async function linuxKeys(browser: Browser, host: Host, signal: AbortSignal): Promise<Buffer[]> {
  const application = browser.secret?.application ?? "chromium";
  // KWallet names the entry after the same keyring owner: Edge and Opera use Chromium's.
  const name = `${application.slice(0, 1).toUpperCase()}${application.slice(1)}`;
  const options = { signal, timeoutMs: PROMPT_MS };
  // shortcut: KWallet is asked only for its default wallet name; read it over D-Bus if renamed.
  const secret =
    line(await host.run("secret-tool", ["lookup", "application", application], options)) ||
    line(
      await host.run(
        "kwallet-query",
        ["--read-password", `${name} Safe Storage`, "--folder", `${name} Keys`, "kdewallet"],
        options,
      ),
    );
  // Chromium writes under an empty password when the keyring failed it.
  return [...(secret ? [derive(secret, 1)] : []), derive("", 1)];
}

async function macKeys(browser: Browser, host: Host, signal: AbortSignal): Promise<Buffer[]> {
  const secret = line(
    await host.run(
      "security",
      ["find-generic-password", "-w", "-s", `${browser.secret?.name} Safe Storage`],
      { signal, timeoutMs: PROMPT_MS },
    ),
  );
  return secret ? [derive(secret, 1003)] : [];
}

async function windowsKeys(root: string, host: Host, signal: AbortSignal): Promise<Buffer[]> {
  const wrapped = (await readLocalState(root)).os_crypt?.encrypted_key;
  if (!wrapped) return [];
  // The stored key starts with the five letters `DPAPI`.
  const key = await dpapi(host, "Unprotect", Buffer.from(wrapped, "base64").subarray(5), signal);
  return key ? [key] : [];
}

/** Asks the system for a key only when an entry needs it, and only once. */
export function chromiumDecrypt(
  browser: Browser,
  root: string,
  host: Host,
  signal: AbortSignal,
): Decrypt {
  let keys: Promise<Buffer[]> | undefined;
  const windows = host.platform === "win32";
  const linux = !windows && host.platform !== "darwin";
  const systemKeys = () => {
    if (windows) return windowsKeys(root, host, signal);
    return linux ? linuxKeys(browser, host, signal) : macKeys(browser, host, signal);
  };
  return async (blob, accept) => {
    const data = blob.subarray(3);
    // `v20` is bound to Chrome itself and stays unread on purpose.
    const version = Buffer.from(blob.subarray(0, 3)).toString("latin1");
    let candidates: Buffer[];
    if (linux && version === "v10") candidates = [derive("peanuts", 1)];
    else if (version === (linux ? "v11" : "v10")) {
      keys ??= systemKeys();
      candidates = await keys;
    } else return undefined;
    for (const key of candidates) {
      const plain = windows ? gcm(key, data) : cbc(key, data);
      const value = plain && accept(plain);
      if (value !== undefined) return value;
    }
    return undefined;
  };
}
