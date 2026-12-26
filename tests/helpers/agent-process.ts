// The built agent as a program behind pipes, the way a window starts it.
import { existsSync } from "node:fs";
import { resolve } from "node:path";

const NAME = process.platform === "win32" ? "flecten-agent.exe" : "flecten-agent";
/** `FLECTEN_AGENT_BIN` names another build, as it does for the app. */
export const AGENT = process.env.FLECTEN_AGENT_BIN || resolve(import.meta.dir, "../../dist", NAME);
if (!existsSync(AGENT)) throw new Error(`${AGENT} is missing. Run "bun run build:agent" first.`);

export type Message = Record<string, unknown>;
type Environment = Record<string, string | undefined>;

/** Nothing of the person, of the test run or of the network reaches an agent under test. */
export function agentEnv(home: string, more: Environment = {}): Environment {
  const outside = ["FLECTEN_", "LIQUID_", "XDG_", "NODE_CHANNEL_"];
  const kept = Object.entries(process.env).filter(
    ([name]) => !outside.some((prefix) => name.startsWith(prefix)),
  );
  return {
    ...Object.fromEntries(kept),
    HOME: home,
    USERPROFILE: home,
    FLECTEN_SECRET_BACKEND: "file",
    FLECTEN_TELEMETRY: "0",
    HTTP_PROXY: "http://127.0.0.1:9",
    HTTPS_PROXY: "http://127.0.0.1:9",
    NO_PROXY: "127.0.0.1,localhost",
    ...more,
  };
}

/** Calls `line` for each line of a pipe. */
export async function readLines(pipe: ReadableStream<Uint8Array>, line: (text: string) => void) {
  const decoder = new TextDecoder();
  let buffer = "";
  for await (const chunk of pipe) {
    buffer += decoder.decode(chunk, { stream: true });
    for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
      line(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
    }
  }
}

const children = new Set<Bun.Subprocess>();

interface SpawnOptions {
  cwd: string;
  env: Environment;
  /** A copy of the agent. */
  agent?: string;
}

/** Starts the agent with pipes. `killAgents` ends it with the test. */
export function spawnAgent(args: string[], { cwd, env, agent = AGENT }: SpawnOptions) {
  const child = Bun.spawn([agent, ...args], {
    cwd,
    env,
    stdin: "pipe",
    stdout: "pipe",
    stderr: "pipe",
  });
  children.add(child);
  return child;
}

export async function killAgents(): Promise<void> {
  for (const child of children) {
    child.kill("SIGKILL");
    await child.exited;
  }
  children.clear();
}

/** The agent of one project, with everything it said. */
export function startCore(cwd: string, env: Environment) {
  const child = spawnAgent([], { cwd, env: { FLECTEN_CWD: cwd, ...env } });
  const messages: Message[] = [];
  const waiting = new Set<() => void>();
  let errors = "";
  let commands = 0;
  void readLines(child.stderr, (line) => {
    errors += `${line}\n`;
  });
  void readLines(child.stdout, (line) => {
    messages.push(JSON.parse(line) as Message);
    for (const wake of waiting) wake();
  });
  const core = {
    child,
    messages,
    post(command: Message) {
      child.stdin.write(`${JSON.stringify(command)}\n`);
      child.stdin.flush();
    },
    /** The first message that matches, from the message at `from` on. */
    next(match: (message: Message) => boolean, timeoutMs = 30_000, from = 0): Promise<Message> {
      return new Promise((done, fail) => {
        const settle = (finish: () => void) => {
          clearTimeout(timer);
          waiting.delete(check);
          finish();
        };
        const timer = setTimeout(() => {
          const last = messages.slice(-5).map((message) => JSON.stringify(message).slice(0, 500));
          settle(() => fail(new Error(`No such message.\n${last.join("\n")}\n${errors}`)));
        }, timeoutMs);
        const check = () => {
          const found = messages.slice(from).find(match);
          if (found) settle(() => done(found));
        };
        waiting.add(check);
        check();
      });
    },
    /** Sends a command and returns its response; a refused one throws its error. */
    async send(type: string, input: Message = {}): Promise<Message> {
      commands += 1;
      const requestId = `test-${commands}`;
      core.post({ ...input, type, requestId });
      const response = await core.next((message) => message.requestId === requestId);
      if (response.ok !== true) throw new Error(String(response.error));
      return response;
    },
    /** Closes the pipe as a window does, and returns the exit code. */
    exit(): Promise<number> {
      child.stdin.end();
      return child.exited;
    },
  };
  return core;
}
export type Core = ReturnType<typeof startCore>;

export const isType = (type: string) => (message: Message) => message.type === type;
