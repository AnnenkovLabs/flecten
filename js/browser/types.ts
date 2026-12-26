import type { BrowserContext, CDPSession, Locator, Page } from "playwright-core";
import type { BrowserLogEntry, BrowserMode } from "../../shared/browser";

export type StorageState = Awaited<ReturnType<BrowserContext["storageState"]>>;
export type StoredCookie = StorageState["cookies"][number];

/** Console messages or requests of one tab, oldest first, with bounded history. */
export interface TabLog<Detail> {
  entries(): readonly BrowserLogEntry[];
  detail(id: number): Detail | undefined;
}

/** One open tab, as the tools see it. */
export interface BrowserTab {
  readonly id: number;
  readonly page: Page;
  readonly mode: BrowserMode;
  /** Resolves a ref from the last snapshot, such as `e12` or `f1e3`. */
  locator(ref: string): Locator;
  /** Chrome DevTools Protocol of this tab; only in `devtools` mode. */
  cdp(): Promise<CDPSession>;
}

/** What a tool step gives back: text for the model and pictures to attach. */
export interface StepReply {
  ok: boolean;
  text: string;
  images?: { bytes: Uint8Array; mimeType: "image/jpeg" | "image/png" }[];
}
