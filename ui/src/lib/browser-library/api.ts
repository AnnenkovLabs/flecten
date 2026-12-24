import {
  type BrowserLibraryCommand,
  type BrowserLibraryReply,
  BrowserLibraryReplySchema,
} from "../../../../shared/browser-library";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";

export async function library(
  command: BrowserLibraryCommand,
  timeoutMs = 30_000,
): Promise<BrowserLibraryReply> {
  const response = await requestAgent({ type: "browser.library", ...command }, timeoutMs);
  return BrowserLibraryReplySchema.parse(response.library ?? {});
}

/** One field of a reply that the command must have filled. */
export async function ask<K extends keyof BrowserLibraryReply>(
  field: K,
  command: BrowserLibraryCommand,
  timeoutMs?: number,
): Promise<NonNullable<BrowserLibraryReply[K]>> {
  const value = (await library(command, timeoutMs))[field];
  if (value === undefined) throw new Error(t("The browser gave no answer."));
  return value as NonNullable<BrowserLibraryReply[K]>;
}
