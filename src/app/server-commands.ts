import { z } from "zod";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { productEnv } from "../../shared/environment.cjs";
import { ServerLinkStateSchema, ServerStateSchema } from "../../shared/server";
import { DaemonClient } from "../daemon/client";
import { type CommandInput, required, strings } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const SERVER_COMMANDS = [
  "link.connect",
  "link.disconnect",
  "link.migrate",
  "link.share",
  "link.state",
  "server.clone",
  "server.providers.copy",
  "server.remove",
  "server.state",
] as const;
export type ServerCommandType = (typeof SERVER_COMMANDS)[number];

const TIMEOUT_MS = 130_000;
const Value = z.object({ value: z.unknown() });

/** What only the daemon knows (the link, the server's projects) is asked of the daemon of this profile. */
async function daemon(method: string, path: string, body?: unknown) {
  const profile = productEnv("PROFILE")?.trim();
  const record = profile ? readDaemonRecord(profile) : null;
  if (!record) throw new Error("The daemon is not running.");
  return new DaemonClient(record).call(method, path, body, AbortSignal.timeout(TIMEOUT_MS));
}

/** A command that runs at the server: here when this daemon is the server, over the link otherwise. */
export async function atServer(command: Record<string, unknown>) {
  return Value.parse(await daemon("POST", "/v1/server/command", { command })).value;
}

const Response = z.looseObject({ ok: z.boolean(), error: z.string().optional() });

/** A command for the Lines home of the server: the answer is the runtime's response document, without its envelope. */
export async function atServerHome(input: Record<string, unknown>) {
  const { requestId: _requestId, clientId: _clientId, ...command } = input;
  const {
    type: _type,
    requestId: _id,
    ok,
    error,
    ...payload
  } = Response.parse(await atServer(command));
  if (!ok) throw new Error(error ?? "The server refused the command.");
  return payload;
}

/** The server's folders as this computer's daemon last listed them; none when it is not linked. */
export async function linkedProjects() {
  const profile = productEnv("PROFILE")?.trim();
  const record = profile ? readDaemonRecord(profile) : null;
  if (!record) return undefined;
  const reply = await new DaemonClient(record)
    .call("GET", "/v1/link/projects", undefined, AbortSignal.timeout(20_000))
    .then((value) =>
      z
        .object({
          linked: z.boolean(),
          online: z.boolean(),
          projects: z.array(z.looseObject({ projectRoot: z.string().nullable() })),
        })
        .parse(value),
    )
    // Without the link the list still shows the folders of this computer.
    .catch(() => undefined);
  return reply?.linked ? reply : undefined;
}

const linkState = async (method: string, path = "/v1/link", body?: unknown) => ({
  state: ServerLinkStateSchema.parse(await daemon(method, path, body)),
});

export function serverHandlers(app: AppService): Record<ServerCommandType, Handler> {
  const forward = (input: CommandInput) => {
    const { requestId: _requestId, clientId: _clientId, ...command } = input;
    return atServer(command);
  };
  return {
    "link.connect": (input) =>
      linkState("POST", "/v1/link", { url: required(input, "url"), code: required(input, "code") }),
    "link.disconnect": () => linkState("DELETE"),
    "link.migrate": () => linkState("POST", "/v1/link/migrate", {}),
    "link.share": (input) => linkState("PUT", "/v1/link/shared", { paths: strings(input.paths) }),
    "link.state": () => linkState("GET"),
    "server.state": async (input) => ({ state: ServerStateSchema.parse(await forward(input)) }),
    "server.clone": async (input) => ({
      project: z.object({ project: z.unknown() }).parse(await forward(input)).project,
    }),
    "server.remove": async (input) => {
      await forward(input);
      return {};
    },
    "server.providers.copy": async (input) => ({
      providers: z.object({ providers: z.array(z.string()) }).parse(
        await atServer({
          type: "server.providers.copy",
          providers: app.exportProviders(strings(input.providers)),
        }),
      ).providers,
    }),
  };
}
