import { z } from "zod";
import {
  ComputerFoldersSchema,
  ComputerProjectsSchema,
  ComputerSchema,
  type ComputerStep,
  type ComputersState,
  ComputersStateSchema,
} from "../../../../shared/computers";
import { type Move, MoveLookSchema, MoveSchema } from "../../../../shared/moves";
import { requestAgent } from "../desktop";

type Inputs = {
  "computers.list": object;
  /** The folders of a computer are left out while its `revision` is the one named here. */
  "computers.projects": { known?: Record<string, number> };
  "computers.pair": { url: string; code: string };
  "computers.ssh.hosts": object;
  "computers.ssh": { host: string; install?: boolean };
  "computers.update": { id: string };
  "computers.rename": { id: string; name: string };
  "computers.retry": { id?: string };
  "computers.remove": { id: string };
  "computers.folders": { id: string; path?: string };
  "computers.projects.add": { id: string; path: string };
  "computers.wake": { id: string };
  "computers.move.look": { from: MoveFrom; sessionId: string };
  "computers.move": {
    from: MoveFrom;
    sessionId: string;
    /** Without `cwd` a new folder is made there. */
    to: { location?: string | undefined; cwd?: string | undefined };
    include?: string[];
  };
  "computers.move.cancel": { id: string };
  "computers.moves": object;
  "computers.ports": { id: string };
  "computers.ports.open": { id: string; port: number };
  "computers.ports.close": { id: string; port: number };
};
/** Where a chat is: the folder, and the computer unless it is this one. */
export interface MoveFrom {
  location?: string | undefined;
  cwd: string;
}
export type ComputersCommand = { [K in keyof Inputs]: { type: K } & Inputs[K] }[keyof Inputs];
/** Sent by the daemon to every workspace: the list changed, or adding over SSH moved on. */
export type ComputersEvent =
  | ({ type: "computers.changed" } & ComputersState)
  | { type: "computers.step"; host: string; step: ComputerStep }
  | { type: "computers.moves.changed"; moves: Move[] };

const computer = z.object({ computer: ComputerSchema });
const Port = z.object({
  port: z.number().int().min(1).max(65535),
  program: z.string().nullable(),
  cwd: z.string().nullable(),
  /** Set while it is open here. */
  local: z.number().int().min(1).max(65535).optional(),
});

export type ComputerPort = z.infer<typeof Port>;
const responses = {
  "computers.list": ComputersStateSchema,
  "computers.projects": z.object({
    computers: z.array(ComputerProjectsSchema.partial({ projects: true })),
  }),
  "computers.pair": computer,
  "computers.ssh.hosts": z.object({ hosts: z.array(z.string()) }),
  "computers.ssh": computer,
  "computers.update": computer,
  "computers.rename": computer,
  "computers.retry": z.object({}),
  "computers.remove": z.object({}),
  "computers.folders": ComputerFoldersSchema,
  "computers.projects.add": z.object({
    project: z.object({ path: z.string(), name: z.string() }),
  }),
  "computers.wake": z.object({}),
  "computers.move.look": z.object({ look: MoveLookSchema }),
  "computers.move": z.object({ move: MoveSchema }),
  "computers.move.cancel": z.object({}),
  "computers.moves": z.object({ moves: z.array(MoveSchema) }),
  "computers.ports": z.object({ ports: z.array(Port) }),
  "computers.ports.open": z.object({ local: z.number().int().min(1).max(65535) }),
  "computers.ports.close": z.object({}),
};
/** Setting Flecten up on another computer downloads it there first. */
const timeouts: Partial<Record<keyof Inputs, number>> = {
  "computers.pair": 60_000,
  "computers.ssh": 620_000,
  "computers.update": 620_000,
  "computers.wake": 100_000,
  "computers.move.look": 60_000,
  "computers.move": 120_000,
  "computers.move.cancel": 60_000,
};

export async function call<K extends keyof Inputs>(type: K, input: Inputs[K]) {
  const data = await requestAgent({ type, ...input } as ComputersCommand, timeouts[type]);
  return responses[type].parse(data) as z.output<(typeof responses)[K]>;
}
