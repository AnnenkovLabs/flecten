import { randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { VaultState } from "../../../shared/browser-library";
import { withFileLock } from "../../config/secrets";
import { atomicWrite, renameWithRetry } from "../../util/atomic";
import { syncDirectory } from "../../util/durable";
import { DataSchema, emptyData, PlainFileSchema, type VaultData } from "./data";
import type { Host } from "./host";
import { fromPlainFile } from "./items";
import { deleteKey, loadKey, preferredPlace, storeKey } from "./key-store";
import {
  type Envelope,
  EnvelopeSchema,
  type Header,
  seal,
  unseal,
  unwrapKey,
  wrapKey,
} from "./seal";

/** The person's password locked the vault; `vault.unlock` opens it. */
export class VaultLockedError extends Error {
  override name = "VaultLockedError";
  constructor() {
    super("The saved logins are locked. The person can unlock them in the Flecten window.");
  }
}

interface Loaded {
  data: VaultData;
  /** Absent until the vault is first written in the encrypted form. */
  header?: Header;
  plainFile?: boolean;
}

const headerOf = ({ key, keyId, lockAfterMinutes, wrap }: Envelope): Header => ({
  key,
  keyId,
  lockAfterMinutes,
  ...(wrap ? { wrap } : {}),
});

/** The encrypted file: reading it, changing it safely and opening it. */
export function openStore(dir: string, host: Host) {
  const path = join(dir, "logins.json");
  /** The key in memory, with the last time the vault was used. */
  let held: { keyId: string; key: Buffer; used: number } | undefined;

  const hold = (keyId: string, key: Buffer) => {
    held = { keyId, key, used: Date.now() };
  };

  function heldKey(header: Header): Buffer | undefined {
    if (held?.keyId !== header.keyId) return undefined;
    const idle = Date.now() - held.used;
    if (header.wrap && header.lockAfterMinutes && idle > header.lockAfterMinutes * 60_000)
      held = undefined;
    return held?.key;
  }

  async function keyFor(header: Header): Promise<Buffer> {
    const known = heldKey(header);
    if (known) {
      hold(header.keyId, known);
      return known;
    }
    if (header.key === "password") throw new VaultLockedError();
    const key = await loadKey(header.key, dir, header.keyId, host);
    // Nothing is replaced or moved here: the keychain may only be closed for now.
    if (!key)
      throw new Error("The key of the saved logins is not available. Unlock the system keychain.");
    hold(header.keyId, key);
    return key;
  }

  async function parsed(): Promise<unknown> {
    let text: string;
    try {
      text = await readFile(path, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
      throw error;
    }
    try {
      return JSON.parse(text) as unknown;
    } catch {
      return null;
    }
  }

  async function broken(): Promise<Loaded> {
    await renameWithRetry(path, join(dir, `logins.broken-${Date.now()}.json`));
    return { data: emptyData() };
  }

  async function load(): Promise<Loaded> {
    const file = await parsed();
    if (file === undefined) return { data: emptyData() };
    const plain = PlainFileSchema.safeParse(file);
    if (plain.success) return { data: fromPlainFile(plain.data), plainFile: true };
    const envelope = EnvelopeSchema.safeParse(file);
    if (!envelope.success) return broken();
    const text = unseal(envelope.data, await keyFor(envelope.data));
    if (text === undefined) return broken();
    try {
      return { data: DataSchema.parse(JSON.parse(text)), header: headerOf(envelope.data) };
    } catch {
      return broken();
    }
  }

  /** Writes beside the file, reads it back, and only then takes its place. */
  async function write(header: Header, key: Buffer, plain: string): Promise<void> {
    const next = `${path}.new`;
    await atomicWrite(next, JSON.stringify(seal(header, key, plain)), 0o600);
    const back = EnvelopeSchema.parse(JSON.parse(await readFile(next, "utf8")));
    if (unseal(back, key) !== plain) throw new Error("The saved logins could not be written.");
    await renameWithRetry(next, path);
    await syncDirectory(dir);
  }

  async function newKey(lockAfterMinutes: number, password?: string) {
    const key = randomBytes(32);
    const keyId = randomBytes(8).toString("hex");
    const header: Header = password
      ? { key: "password", keyId, lockAfterMinutes, wrap: await wrapKey(key, password) }
      : { key: await storeKey(dir, keyId, key, host), keyId, lockAfterMinutes };
    return { key, header };
  }

  const locked = <T>(task: () => Promise<T>) => withFileLock(join(dir, "logins.lock"), task);

  async function update<T>(change: (data: VaultData) => T): Promise<T> {
    // A keychain prompt may take long, so the key is fetched before the file is locked.
    await load();
    return locked(async () => {
      const { data, header, plainFile } = await load();
      const before = JSON.stringify(data);
      const result = change(data);
      const after = JSON.stringify(data);
      if (after === before && !plainFile) return result;
      if (header) await write(header, await keyFor(header), after);
      else {
        const created = await newKey(0);
        await write(created.header, created.key, after);
        hold(created.header.keyId, created.key);
      }
      return result;
    });
  }

  async function header(): Promise<Header | undefined> {
    const envelope = EnvelopeSchema.safeParse(await parsed());
    return envelope.success ? headerOf(envelope.data) : undefined;
  }

  async function open(current: Header, password: string): Promise<void> {
    const key = current.wrap && (await unwrapKey(current.wrap, password));
    if (!key) throw new Error("Wrong password.");
    hold(current.keyId, key);
  }

  return {
    update,
    async read(): Promise<VaultData> {
      const loaded = await load();
      if (!loaded.plainFile) return loaded.data;
      // An unencrypted file of an earlier version is taken over on first sight; items get
      // their ids then, so it is read again.
      await update(() => undefined);
      return (await load()).data;
    },
    async state(): Promise<VaultState> {
      const current = await header();
      return {
        key: current?.key ?? preferredPlace(host),
        locked: current?.key === "password" && !heldKey(current),
        lockAfterMinutes: current?.lockAfterMinutes ?? 0,
      };
    },
    lock(): void {
      held = undefined;
    },
    async unlock(password: string): Promise<void> {
      const current = await header();
      if (current?.wrap) await open(current, password);
    },
    async password(change: {
      current?: string | undefined;
      next: string;
      lockAfterMinutes: number;
    }): Promise<void> {
      const before = await header();
      // Even an open vault asks for the password before it is changed.
      if (before?.wrap) await open(before, change.current ?? "");
      else await update(() => undefined);
      await load();
      await locked(async () => {
        const { data, header: old } = await load();
        const keep = old && !old.wrap && !change.next;
        const made = keep
          ? {
              key: await keyFor(old),
              header: { ...old, lockAfterMinutes: change.lockAfterMinutes },
            }
          : await newKey(change.lockAfterMinutes, change.next || undefined);
        await write(made.header, made.key, JSON.stringify(data));
        hold(made.header.keyId, made.key);
        if (old && old.key !== "password" && old.keyId !== made.header.keyId)
          await deleteKey(old.key, dir, old.keyId, host);
      });
    },
  };
}

export type Store = ReturnType<typeof openStore>;
