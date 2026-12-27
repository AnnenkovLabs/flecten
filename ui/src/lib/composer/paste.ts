import { describeDroppedFiles } from "../desktop";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { PickedFile } from "./attachments";

/**
 * The files a paste carries, or null when it carries none and the editor should handle it.
 * `preventDefault` runs before the first await, so the editor never inserts the raw clipboard.
 */
export async function pastedFiles(
  event: ClipboardEvent,
  pasteImage: () => Promise<PickedFile[] | null>,
): Promise<PickedFile[] | null> {
  const pasted = [...(event.clipboardData?.files ?? [])];
  const hasImage = [...(event.clipboardData?.items ?? [])].some((item) =>
    item.type.startsWith("image/"),
  );
  if (pasted.length === 0 && !hasImage) return null;
  event.preventDefault();
  const { accepted, unsent } = await describeDroppedFiles(pasted);
  // A file that could not be sent is already reported: the clipboard is not read in its place.
  const read = accepted.filter((file) => file !== undefined);
  if (read.length > 0 || unsent > 0) return read;
  const image = await pasteImage();
  if (image) return image;
  if (hasImage) toast.error(t("Clipboard image format is not supported."));
  return [];
}
