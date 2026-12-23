import { type LocalAtlasSpace, LocalAtlasSpaceSchema } from "../../../../shared/atlas";
import { productEnv } from "../../../../shared/environment.cjs";

export const spaceArgument = LocalAtlasSpaceSchema.optional().describe(
  "project (default) or personal. A chat without a project has only personal.",
);

export const defaultSpace = (): LocalAtlasSpace =>
  productEnv("PROJECTLESS") === "1" ? "personal" : "project";
