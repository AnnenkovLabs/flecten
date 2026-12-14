import {
  type InlineImage,
  InlineImagesSchema,
  MAX_INLINE_IMAGES,
} from "../../../shared/inline-images";
import { MAX_PROMPT_CHARS } from "./desktop";
import { i18n, t } from "./i18n.svelte";
import { toast } from "./toast.svelte";

export function promptTooLongMessage(): string {
  return t("Message is too long (maximum {0} characters).", [
    MAX_PROMPT_CHARS.toLocaleString(i18n.locale),
  ]);
}

/** Check the complete document, not just the last batch of pasted images. */
export function rejectInvalidPrompt(text: string, images: readonly InlineImage[]): boolean {
  if (text.length > MAX_PROMPT_CHARS) toast.error(promptTooLongMessage());
  else if (images.length > MAX_INLINE_IMAGES) {
    toast.error(
      t("Too many image references. Keep at most {0} in this message.", [MAX_INLINE_IMAGES]),
    );
  } else if (images.length && !InlineImagesSchema.safeParse(images).success) {
    toast.error(t("Invalid image reference. Remove it and attach the image again."));
  } else return false;
  return true;
}
