import { type ImageModelsResult, ImagesConfigSchema } from "../../shared/image-generation";
import type { HarnessConfig } from "../config/schema";
import { createImageContext, networkProblem } from "../images/http";
import { listImageModels } from "../images/models";
import { resolveImageService } from "../images/service";
import { redactKnown } from "../util/redact";
import { configSecrets, mergeSecrets } from "./provider-secrets";
import { sandboxFor } from "./service-policy";

const LIST_TIMEOUT_MS = 20_000;

/** Checks a service from Settings, saved or still being edited, and lists its models for free. */
export async function imageModels(
  command: Record<string, unknown>,
  current: HarnessConfig,
  cwd: string,
): Promise<ImageModelsResult> {
  if (typeof command.service !== "string") throw new Error("service is required");
  let config = current;
  try {
    if (command.images !== undefined)
      config = mergeSecrets(
        { ...current, images: ImagesConfigSchema.parse(command.images) },
        current,
        [],
      );
    const service = resolveImageService(config, command.service);
    const sandbox = sandboxFor(config, cwd);
    const { checked, models } = await listImageModels(
      service,
      createImageContext({
        signal: AbortSignal.timeout(LIST_TIMEOUT_MS),
        proxy: service.proxy,
        networkProblem: (url) => networkProblem(url, sandbox),
        report() {},
      }),
    );
    return { ok: true, message: "", checked, models };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return {
      ok: false,
      message: redactKnown(message, configSecrets(config)),
      checked: true,
      models: [],
    };
  }
}
