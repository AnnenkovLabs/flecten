import type { SavedPassword, StoredCookie } from "../types";

/** One stored login whose host is readable without a key; `open` gives `undefined` if it is not. */
export interface Entry<T> {
  host: string;
  open(): Promise<T | undefined>;
}

export interface ProfileData {
  cookies: Entry<StoredCookie>[];
  passwords: Entry<SavedPassword>[];
}

const UTF8 = new TextDecoder("utf-8", { fatal: true });

/** A wrong key can pass the padding check; it almost never also gives valid text. */
export function utf8(bytes: Uint8Array): string | undefined {
  try {
    return UTF8.decode(bytes);
  } catch {
    return undefined;
  }
}
