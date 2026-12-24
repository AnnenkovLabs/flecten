import { createHash } from "node:crypto";
import { readFile, rm } from "node:fs/promises";
import { join, resolve } from "node:path";
import { productEnv } from "../../../shared/environment.cjs";
import { macKeychainStoreCommand } from "../../config/secrets";
import { atomicWrite } from "../../util/atomic";
import { dpapi } from "./dpapi";
import type { Host } from "./host";

/** Where the key of the vault file rests when no password of the person wraps it. */

export type KeyPlace = "keychain" | "file";

const SERVICE = "flecten-browser";
/** Unlocking a keyring may wait for the person. */
const PROMPT_MS = 60_000;

export const preferredPlace = (host: Host): KeyPlace =>
  productEnv("SECRET_BACKEND", host.env) === "file" ? "file" : "keychain";

// Each vault folder and key has its own entry, so changing the key never overwrites the old one.
const account = (dir: string, keyId: string) =>
  `${createHash("sha256").update(resolve(dir)).digest("hex").slice(0, 32)}-${keyId}`;
const keyFile = (dir: string, keyId: string) => join(dir, `logins.${keyId}.key`);
const sealedFile = (dir: string, keyId: string) => join(dir, `logins.${keyId}.dpapi`);

const run = (host: Host, command: string, args: string[], input?: string) =>
  host.run(command, args, {
    signal: AbortSignal.timeout(PROMPT_MS),
    timeoutMs: PROMPT_MS,
    ...(input === undefined ? {} : { input }),
  });

async function readBase64(path: string): Promise<Buffer | undefined> {
  const text = await readFile(path, "utf8").catch(() => undefined);
  return text ? Buffer.from(text.trim(), "base64") : undefined;
}

export async function loadKey(
  place: KeyPlace,
  dir: string,
  keyId: string,
  host: Host,
): Promise<Buffer | undefined> {
  if (place === "file") return readBase64(keyFile(dir, keyId));
  if (host.platform === "win32") {
    const sealed = await readBase64(sealedFile(dir, keyId));
    return sealed && dpapi(host, "Unprotect", sealed, AbortSignal.timeout(PROMPT_MS));
  }
  const output =
    host.platform === "darwin"
      ? await run(host, "security", [
          "find-generic-password",
          "-s",
          SERVICE,
          "-a",
          account(dir, keyId),
          "-w",
        ])
      : await run(host, "secret-tool", [
          "lookup",
          "service",
          SERVICE,
          "account",
          account(dir, keyId),
        ]);
  return output?.trim() ? Buffer.from(output.trim(), "base64") : undefined;
}

async function keepInKeychain(dir: string, keyId: string, key: Buffer, host: Host) {
  const value = key.toString("base64");
  if (host.platform === "win32") {
    const sealed = await dpapi(host, "Protect", key, AbortSignal.timeout(PROMPT_MS));
    if (sealed) await atomicWrite(sealedFile(dir, keyId), sealed.toString("base64"), 0o600);
  } else if (host.platform === "darwin") {
    // `-i` reads the command from stdin, so the key is never a process argument.
    const command = macKeychainStoreCommand(SERVICE, account(dir, keyId), value);
    await run(host, "security", ["-i"], command);
  } else {
    await run(
      host,
      "secret-tool",
      [
        "store",
        "--label=Flecten browser logins",
        "service",
        SERVICE,
        "account",
        account(dir, keyId),
      ],
      value,
    );
  }
}

/** Into the system keychain when it takes the key and gives it back, else into a private file. */
export async function storeKey(
  dir: string,
  keyId: string,
  key: Buffer,
  host: Host,
): Promise<KeyPlace> {
  if (preferredPlace(host) === "keychain") {
    await keepInKeychain(dir, keyId, key, host);
    if ((await loadKey("keychain", dir, keyId, host))?.equals(key)) return "keychain";
  }
  await atomicWrite(keyFile(dir, keyId), key.toString("base64"), 0o600);
  return "file";
}

export async function deleteKey(
  place: KeyPlace,
  dir: string,
  keyId: string,
  host: Host,
): Promise<void> {
  if (place === "file") await rm(keyFile(dir, keyId), { force: true });
  else if (host.platform === "win32") await rm(sealedFile(dir, keyId), { force: true });
  else if (host.platform === "darwin")
    await run(host, "security", [
      "delete-generic-password",
      "-s",
      SERVICE,
      "-a",
      account(dir, keyId),
    ]);
  else
    await run(host, "secret-tool", ["clear", "service", SERVICE, "account", account(dir, keyId)]);
}
