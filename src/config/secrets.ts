import { createHash } from "node:crypto";
import { realpathSync } from "node:fs";
import { mkdir, open, readFile, stat, unlink } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { productEnv } from "../../shared/environment.cjs";
import { projectPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";

export type Secrets = Record<string, string>;
export type SecretBackend = "keychain" | "file";

const SERVICE = "flecten";
const LEGACY_SERVICE = "liquid-harness";
const LOCK_STALE_MS = 15_000;
const LOCK_WAIT_MS = 10_000;
const LOCK_POLL_MS = 25;
const UNLOCKABLE_LOCK = new Set(["EACCES", "EPERM", "EROFS", "ENOTSUP", "ENOSYS", "EINVAL"]);

let forcedBackend: SecretBackend | undefined;
let detectedBackend: SecretBackend | undefined;
const inProcessLocks = new Map<string, Promise<unknown>>();

export function setSecretBackend(backend: SecretBackend | undefined): void {
  forcedBackend = backend;
  detectedBackend = undefined;
}

function hasCommand(command: string): boolean {
  try {
    return Bun.which(command) !== null;
  } catch {
    return false;
  }
}

export function secretBackend(): SecretBackend {
  if (forcedBackend) return forcedBackend;
  if (detectedBackend) return detectedBackend;
  if (productEnv("SECRET_BACKEND") === "file") {
    detectedBackend = "file";
  } else if (productEnv("SECRET_BACKEND") === "keychain") {
    detectedBackend = "keychain";
  } else if (process.platform === "linux" && hasCommand("secret-tool")) {
    detectedBackend = "keychain";
  } else if (process.platform === "darwin" && hasCommand("security")) {
    detectedBackend = "keychain";
  } else {
    detectedBackend = "file";
  }
  return detectedBackend;
}

export function secretsPath(cwd: string): string {
  return join(projectPaths(cwd).flecten, "secrets.json");
}

function lockKey(path: string): string {
  return resolve(path);
}

function errorCode(error: unknown): string {
  return typeof error === "object" &&
    error !== null &&
    "code" in error &&
    typeof error.code === "string"
    ? error.code
    : "";
}

function pidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return errorCode(error) === "EPERM";
  }
}

async function isStaleLock(lockPath: string): Promise<boolean> {
  try {
    const info = await stat(lockPath);
    if (Date.now() - info.mtimeMs >= LOCK_STALE_MS) return true;
    const raw = await readFile(lockPath, "utf8");
    const parsed = JSON.parse(raw) as { pid?: unknown };
    if (typeof parsed.pid === "number" && Number.isInteger(parsed.pid) && parsed.pid > 0) {
      return !pidAlive(parsed.pid);
    }
    return false;
  } catch {
    return false;
  }
}

/** Serializes read-modify-write file updates both within a process and across sidecars. */
export async function withFileLock<T>(
  lockPath: string,
  fn: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  const key = lockKey(lockPath);
  const previous = inProcessLocks.get(key) ?? Promise.resolve();
  let releaseQueue!: () => void;
  const gate = new Promise<void>((done) => {
    releaseQueue = done;
  });
  const tail = previous.then(() => gate);
  inProcessLocks.set(key, tail);

  await previous;
  try {
    signal?.throwIfAborted();
    let acquired = false;
    try {
      await mkdir(dirname(lockPath), { recursive: true });
      const deadline = Date.now() + LOCK_WAIT_MS;
      while (!acquired) {
        signal?.throwIfAborted();
        try {
          const handle = await open(lockPath, "wx", 0o600);
          try {
            await handle.writeFile(
              JSON.stringify({ pid: process.pid, createdAt: Date.now() }),
              "utf8",
            );
          } finally {
            await handle.close();
          }
          acquired = true;
        } catch (error) {
          const code = errorCode(error);
          if (UNLOCKABLE_LOCK.has(code)) break;
          if (code !== "EEXIST") throw error;
          if (await isStaleLock(lockPath)) {
            await unlink(lockPath).catch(() => undefined);
            continue;
          }
          if (Date.now() >= deadline) {
            await unlink(lockPath).catch(() => undefined);
            break;
          }
          await sleep(LOCK_POLL_MS, undefined, signal ? { signal } : undefined);
        }
      }
    } catch (error) {
      if (!UNLOCKABLE_LOCK.has(errorCode(error))) throw error;
    }

    try {
      return await fn();
    } finally {
      if (acquired) await unlink(lockPath).catch(() => undefined);
    }
  } finally {
    releaseQueue();
    if (inProcessLocks.get(key) === tail) inProcessLocks.delete(key);
  }
}

function secretsLockPath(cwd: string): string {
  return `${secretsPath(cwd)}.lock`;
}

export async function waitForSecretWrites(cwd: string): Promise<void> {
  await inProcessLocks.get(lockKey(secretsLockPath(cwd)));
}

function account(cwd: string, name: string): string {
  let project = resolve(cwd);
  try {
    project = realpathSync.native(project);
  } catch {}
  return `${createHash("sha256").update(project).digest("hex")}:${name}`;
}

const KEYCHAIN_CONCURRENCY = 8;

async function keychainGetAsync(name: string, service = SERVICE): Promise<string | undefined> {
  try {
    const cmd =
      process.platform === "linux"
        ? ["secret-tool", "lookup", "service", service, "key", name]
        : process.platform === "darwin"
          ? ["security", "find-generic-password", "-s", service, "-a", name, "-w"]
          : null;
    if (!cmd) return undefined;
    const proc = Bun.spawn(cmd, { stdout: "pipe", stderr: "ignore" });
    const [text, code] = await Promise.all([new Response(proc.stdout).text(), proc.exited]);
    if (code !== 0) return undefined;
    const value = text.trim();
    return value.length > 0 ? value : undefined;
  } catch {
    return undefined;
  }
}

/** Lists existing keychain keys for one Linux libsecret service in a single process spawn. */
async function linuxKeychainIndex(service: string): Promise<Set<string> | undefined> {
  try {
    const proc = Bun.spawn(["secret-tool", "search", "--all", "service", service], {
      stdout: "ignore",
      stderr: "pipe",
    });
    const [stderr, code] = await Promise.all([new Response(proc.stderr).text(), proc.exited]);
    if (code !== 0) return undefined;
    const keys = new Set<string>();
    for (const raw of stderr.split("\n")) {
      const line = raw.trim();
      if (line.startsWith("attribute.key = ")) {
        keys.add(line.slice("attribute.key = ".length));
      }
    }
    return keys;
  } catch {
    return undefined;
  }
}

async function runBounded<T>(items: readonly T[], limit: number, fn: (item: T) => Promise<void>) {
  let next = 0;
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (next < items.length) {
      const item = items[next++];
      if (item !== undefined) await fn(item);
    }
  });
  await Promise.all(workers);
}

export function macKeychainStoreCommand(service: string, name: string, value: string): string {
  const safe = (text: string): string => {
    if (!text) throw new Error("Invalid keychain identifier");
    for (let i = 0; i < text.length; i += 1) {
      const code = text.charCodeAt(i);
      if (code < 32 || text[i] === '"' || text[i] === "\\") {
        throw new Error("Invalid keychain identifier");
      }
    }
    return text;
  };
  const hex = Buffer.from(value, "utf8").toString("hex");
  return `add-generic-password -s "${safe(service)}" -a "${safe(name)}" -X "${hex}" -U\n`;
}

function keychainSet(name: string, value: string): boolean {
  try {
    if (process.platform === "linux") {
      const result = Bun.spawnSync(
        ["secret-tool", "store", "--label", `Flecten ${name}`, "service", SERVICE, "key", name],
        { stdin: Buffer.from(value), stdout: "pipe", stderr: "pipe" },
      );
      return result.success;
    }
    if (process.platform === "darwin") {
      const command = macKeychainStoreCommand(SERVICE, name, value);
      const result = Bun.spawnSync(["security", "-i"], {
        stdin: Buffer.from(command, "utf8"),
        stdout: "pipe",
        stderr: "pipe",
      });
      return result.success && !result.stderr.toString().includes("security:");
    }
  } catch {}
  return false;
}

function keychainDelete(name: string, service = SERVICE): void {
  try {
    if (process.platform === "linux") {
      Bun.spawnSync(["secret-tool", "clear", "service", service, "key", name], {
        stdout: "pipe",
        stderr: "pipe",
      });
    } else if (process.platform === "darwin") {
      Bun.spawnSync(["security", "delete-generic-password", "-s", service, "-a", name], {
        stdout: "pipe",
        stderr: "pipe",
      });
    }
  } catch {}
}

async function readSecretsFile(path: string): Promise<Secrets> {
  const output: Secrets = {};
  try {
    // Bun.file().json() never settled on Windows for a missing file; node:fs rejects with ENOENT.
    const value = JSON.parse(await readFile(path, "utf8")) as unknown;
    if (typeof value === "object" && value !== null && !Array.isArray(value)) {
      for (const [key, entry] of Object.entries(value)) {
        if (typeof entry === "string" && entry.length > 0) output[key] = entry;
      }
    }
  } catch {}
  return output;
}

export async function loadSecrets(cwd: string, names: string[] = []): Promise<Secrets> {
  const output = await readSecretsFile(secretsPath(cwd));
  if (secretBackend() === "keychain" && names.length > 0) {
    let primaryIndex: Set<string> | undefined;
    let legacyIndex: Set<string> | undefined;
    if (process.platform === "linux" && names.length > 2) {
      [primaryIndex, legacyIndex] = await Promise.all([
        linuxKeychainIndex(SERVICE),
        linuxKeychainIndex(LEGACY_SERVICE),
      ]);
    }
    const entries = names.map((name) => ({ name, key: account(cwd, name) }));
    await runBounded(entries, KEYCHAIN_CONCURRENCY, async ({ name, key }) => {
      const checkPrimary = !primaryIndex || primaryIndex.has(key);
      const primary = checkPrimary ? await keychainGetAsync(key, SERVICE) : undefined;
      if (primary) {
        output[name] = primary;
        return;
      }
      const checkLegacy = !legacyIndex || legacyIndex.has(key);
      const legacy = checkLegacy ? await keychainGetAsync(key, LEGACY_SERVICE) : undefined;
      if (legacy) output[name] = legacy;
    });
  }
  return output;
}

export async function saveSecrets(
  cwd: string,
  secrets: Secrets,
  options: { deletes?: string[] } = {},
): Promise<void> {
  const path = secretsPath(cwd);
  await withFileLock(secretsLockPath(cwd), async () => {
    const deletes = new Set(options.deletes ?? []);
    const existing = await readSecretsFile(path);

    if (secretBackend() === "keychain") {
      let ok = true;
      for (const name of deletes) {
        keychainDelete(account(cwd, name));
        keychainDelete(account(cwd, name), LEGACY_SERVICE);
      }
      for (const [name, value] of Object.entries(secrets)) {
        if (keychainSet(account(cwd, name), value)) continue;
        ok = false;
        // An older keychain entry would win over the copy that now goes to the file.
        keychainDelete(account(cwd, name));
      }
      if (ok) {
        for (const name of deletes) delete existing[name];
        for (const name of Object.keys(secrets)) delete existing[name];
        if (Object.keys(existing).length > 0) {
          await atomicWrite(path, `${JSON.stringify(existing, null, 2)}\n`, 0o600);
        } else {
          await unlink(path).catch(() => undefined);
        }
        return;
      }
    }

    const merged: Secrets = { ...existing, ...secrets };
    for (const name of deletes) delete merged[name];
    if (
      Object.keys(merged).length === 0 &&
      Object.keys(existing).length === 0 &&
      Object.keys(secrets).length === 0
    ) {
      return;
    }
    await atomicWrite(path, `${JSON.stringify(merged, null, 2)}\n`, 0o600);
  });
}
