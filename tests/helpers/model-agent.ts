// The built agent in a project of its own, with a scripted model on the loopback.
import { mkdir, mkdtemp, realpath, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { agentEnv, isType, killAgents, type Message, startCore } from "./agent-process";
import { type FakeModel, fakeModel } from "./fake-model";
import { removeFolder } from "./remove-folder";
import { commitAll, git, writeFiles } from "./repo";

const homes: string[] = [];
const models: FakeModel[] = [];

export interface ModelAgentOptions {
  files?: Record<string, string>;
  /** Merged over the settings below. */
  config?: Message;
  git?: boolean;
  args?: string[];
}

/** A project, its settings with the scripted model, and the environment for the agent. */
export async function modelProject(options: ModelAgentOptions = {}) {
  const home = await realpath(await mkdtemp(join(tmpdir(), "flecten-model-agent-")));
  homes.push(home);
  const cwd = join(home, "project");
  await mkdir(cwd);
  await writeFiles(cwd, options.files ?? { "README.md": "hello\n" });
  if (options.git) {
    git(cwd, ["init", "--quiet"]);
    git(cwd, ["config", "--local", "core.autocrlf", "false"]);
    commitAll(cwd, "initial");
  }
  const model = fakeModel();
  models.push(model);
  const config = {
    useDefaults: false,
    conversation: { enabled: false },
    catalog: { autoRefresh: false },
    provider: "fake",
    model: "fake-1",
    providers: {
      fake: {
        protocol: "openai-chat",
        baseUrl: `${model.url}/v1`,
        models: { "fake-1": { name: "Fake", tools: true, reasoning: true } },
      },
    },
    permissions: { read: "allow", write: "allow", shell: "allow", rules: [] },
    ...options.config,
  };
  await writeFile(join(home, "config.json"), JSON.stringify(config));
  const env = agentEnv(home, {
    FLECTEN_CONFIG: join(home, "config.json"),
    FLECTEN_SANDBOX_HOME: join(home, "sandboxes"),
  });
  return { home, cwd, model, env };
}

/** The agent of such a project once it is ready. */
export async function modelAgent(options: ModelAgentOptions = {}) {
  const project = await modelProject(options);
  const core = startCore(project.cwd, project.env);
  await core.next(isType("status"));
  const of = (type: string) => core.messages.filter(isType(type));
  return {
    ...project,
    core,
    of,
    /** Runs a prompt to its end and returns the result. */
    async run(prompt: string, input: Message = {}): Promise<Message> {
      const finished = of("session.finished").length;
      const from = core.messages.length;
      await core.send("run", { sessionId: "s_main", prompt, ...input });
      const { result } = await core
        .next(() => of("session.finished").length > finished, 60_000, from)
        .then(() => of("session.finished").at(-1) as { result: Message });
      return result;
    },
  };
}

export async function cleanupModelAgents(): Promise<void> {
  await killAgents();
  for (const model of models.splice(0)) model.stop();
  await Promise.all(homes.splice(0).map(removeFolder));
}
