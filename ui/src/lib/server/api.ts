import { z } from "zod";
import {
  type ServerLinkState,
  ServerLinkStateSchema,
  ServerStateSchema,
} from "../../../../shared/server";
import { requestAgent } from "../desktop";

type Inputs = {
  "link.connect": { url: string; code: string };
  "link.disconnect": object;
  "link.migrate": object;
  "link.share": { paths: string[] };
  "link.state": object;
  "server.state": object;
  "server.clone": { url: string; name?: string };
  "server.providers.copy": { providers: string[] };
  "server.remove": { path: string };
};
export type ServerCommand = { [K in keyof Inputs]: { type: K } & Inputs[K] }[keyof Inputs];
/** Sent by the daemon to every workspace when the link of this computer changes. */
export type ServerChanged = { type: "link.changed"; state: ServerLinkState };

const linkState = z.object({ state: ServerLinkStateSchema });
const responses = {
  "link.connect": linkState,
  "link.disconnect": linkState,
  "link.migrate": linkState,
  "link.share": linkState,
  "link.state": linkState,
  "server.state": z.object({ state: ServerStateSchema }),
  "server.clone": z.object({ project: z.unknown() }),
  "server.providers.copy": z.object({ providers: z.array(z.string()) }),
  "server.remove": z.object({}),
};
/** Moving lines sends the whole Lines folder, so it gets the longest wait the core allows. */
const timeouts: Partial<Record<keyof Inputs, number>> = {
  "link.connect": 60_000,
  "link.migrate": 140_000,
  "server.clone": 140_000,
};
export async function call<K extends keyof Inputs>(type: K, input: Inputs[K]) {
  const data = await requestAgent({ type, ...input } as ServerCommand, timeouts[type]);
  return responses[type].parse(data) as z.output<(typeof responses)[K]>;
}
