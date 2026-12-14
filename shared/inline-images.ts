import { z } from "zod";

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
export const InlineImagesSchema = z.array(InlineImageSchema).max(100);
