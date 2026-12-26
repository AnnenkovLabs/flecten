import { z } from "zod";
import type {
  AgentService,
  CompactService,
  ModelService,
  ServiceContract,
  ServiceFunction,
  StorageService,
  ToolService,
} from "../platform-sdk";

function serviceContract<T extends ServiceFunction>(id: string): ServiceContract<T> {
  return { id, signature: id, guard: (handler) => handler };
}

/** The steps of the harness that a module may replace or wrap. */
export const contracts = {
  storage: serviceContract<StorageService>("harness.storage@1"),
  agent: serviceContract<AgentService>("harness.agent@1"),
  model: serviceContract<ModelService>("harness.model@1"),
  compact: serviceContract<CompactService>("harness.compact@1"),
  tool: serviceContract<ToolService>("harness.tool@1"),
};

/** User-defined services carry their own schemas, independent of product concepts. */
export function defineService<I, O>(id: string, input: z.ZodType<I>, output: z.ZodType<O>) {
  return {
    id: z.string().min(1).max(200).parse(id),
    signature: JSON.stringify([z.toJSONSchema(input), z.toJSONSchema(output)]),
    guard:
      (handler: (input: I, signal: AbortSignal) => Promise<O>) =>
      async (value: I, signal: AbortSignal) =>
        output.parse(await handler(input.parse(value), signal)),
  } satisfies ServiceContract<(input: I, signal: AbortSignal) => Promise<O>>;
}

export type ServiceMode = "provide" | "replace" | "wrap";

/** Loose form of a service function inside the host; the contract gives authors the exact one. */
export type AnyService = (...args: unknown[]) => unknown;

export interface Registration {
  service: string;
  signature: string;
  mode: ServiceMode;
  /** The function that answers one call; `next` is the step below. */
  apply(next: AnyService): AnyService;
}

/** What a module offers and needs. Closed for registrations once its setup has ended. */
export class Registrations {
  readonly offered: Registration[] = [];
  readonly requirements = new Map<string, string>();
  #sealed = false;

  constructor(readonly owner: string) {}

  seal(): void {
    this.#sealed = true;
  }

  provide<T extends ServiceFunction>(contract: ServiceContract<T>, handler: T): void {
    this.#add(contract, "provide", () => contract.guard(handler));
  }

  replace<T extends ServiceFunction>(contract: ServiceContract<T>, handler: T): void {
    this.#add(contract, "replace", () => contract.guard(handler));
  }

  wrap<T extends ServiceFunction>(contract: ServiceContract<T>, wrap: (next: T) => T): void {
    this.#add(contract, "wrap", (next) => contract.guard(wrap(next)));
  }

  #add<T extends ServiceFunction>(
    contract: ServiceContract<T>,
    mode: ServiceMode,
    apply: (next: T) => T,
  ): void {
    if (this.#sealed)
      throw new Error(`Service owner ${this.owner} no longer accepts registrations`);
    this.offered.push({
      service: contract.id,
      signature: contract.signature,
      mode,
      apply: apply as unknown as Registration["apply"],
    });
  }
}
