import { z } from "zod";

/** Keep existing labels and leave room for still-unclaimed labels in the incoming batch. */
export function imageLabelAllocator(
  reserved: Iterable<string | undefined>,
  incoming: Iterable<string | undefined> = [],
) {
  const assigned = new Set(reserved);
  const preferred = new Set(incoming);
  let index = 1;
  return (label?: string): string => {
    if (!label || assigned.has(label)) {
      do label = `Image ${index++}`;
      while (assigned.has(label) || preferred.has(label));
    }
    assigned.add(label);
    return label;
  };
}

/** UTF-16 coordinates of an atomic image chip in the verbatim composer source, not the DOM. */
export const InlineImageSchema = z.object({
  start: z.number().int().nonnegative().max(200_000),
  path: z.string().min(1).max(4096),
  label: z
    .string()
    .regex(/^Image [1-9][0-9]{0,5}$/)
    .optional(),
});
export type InlineImage = z.infer<typeof InlineImageSchema>;
export const MAX_INLINE_IMAGES = 100;
export const InlineImagesSchema = z.array(InlineImageSchema).max(MAX_INLINE_IMAGES);
