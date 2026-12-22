import { generateKeyPairSync } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { selectProject } from "../../shared/project-index.cjs";
import { createAppService } from "../../src/app/service";
import { startDaemon } from "../../src/daemon/daemon";
import type { ModelEvent } from "../../src/providers/types";
import { FAKE_RUNTIME } from "./daemon";
import { scriptedProvider } from "./fake-provider";

export const REPO = "acme/widgets";
export const { privateKey } = generateKeyPairSync("rsa", {
  modulusLength: 2048,
  privateKeyEncoding: { type: "pkcs1", format: "pem" },
  publicKeyEncoding: { type: "spki", format: "pem" },
});
export const when = (seconds: number) => new Date(Date.now() + seconds * 1000).toISOString();
export const user = (login: string) => ({ login, type: "User" });
export const comment = (id: number, login: string, body: string) => ({
  id,
  html_url: `https://github.test/${REPO}/issues/7#issuecomment-${id}`,
  body,
  user: user(login),
  created_at: when(5),
  updated_at: when(5),
  issue_url: `https://api.github.test/repos/${REPO}/issues/7`,
});
export const issue = (number: number, extra: object = {}) => ({
  number,
  title: number === 7 ? "Parser rewrite" : "Crash on start",
  body: "",
  state: "open",
  html_url: `https://github.test/${REPO}/issues/${number}`,
  user: user("bob"),
  labels: [],
  created_at: when(-60),
  updated_at: when(-60),
  ...extra,
});

/** A fake GitHub: only what the channel calls. Nothing here leaves the machine. */
export function fakeGitHub() {
  const state = {
    comments: [] as object[],
    labelled: [] as object[],
    permissions: { alice: "admin", bob: "write", mallory: "read" } as Record<string, string>,
    posted: new Map<number, string>(),
    log: [] as { method: string; path: string; status: number }[],
    pulls: [] as object[],
    /** Fields merged into the detail of pull request 7. */
    detail: {} as object,
    checks: [] as object[],
    created: [] as Record<string, unknown>[],
    newIssues: [] as object[],
    next: 900,
    /** Answers of a single test; a returned value wins over everything below. */
    route: undefined as
      | ((method: string, path: string, url: URL, body?: Record<string, unknown>) => unknown)
      | undefined,
  };
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const url = new URL(request.url);
      const path = url.pathname;
      const reply = (data: unknown, status = 200) => {
        const text = JSON.stringify(data);
        const etag = `W/"${Bun.hash(text)}"`;
        if (request.method === "GET" && request.headers.get("if-none-match") === etag) {
          state.log.push({ method: request.method, path: path + url.search, status: 304 });
          return new Response(null, { status: 304, headers: { etag } });
        }
        state.log.push({ method: request.method, path: path + url.search, status });
        return new Response(text, {
          status,
          headers: { etag, "content-type": "application/json" },
        });
      };
      const body =
        request.method === "GET"
          ? undefined
          : ((await request.json().catch(() => ({}))) as Record<string, unknown>);
      const own = state.route?.(request.method, path, url, body);
      if (own instanceof Response) {
        state.log.push({ method: request.method, path: path + url.search, status: own.status });
        return own;
      }
      if (own !== undefined) return reply(own);
      if (path === "/app") return reply({});
      if (path === "/app-manifests/abc/conversions")
        return reply(
          { id: 42, slug: "flecten-test", pem: privateKey, webhook_secret: "whsec" },
          201,
        );
      if (path === "/app/installations") return reply([{ id: 1, account: user("alice") }]);
      if (path === "/app/installations/1/access_tokens")
        return reply({ token: "ghs_faketoken", expires_at: when(3600) }, 201);
      if (path === "/installation/repositories")
        return reply({ repositories: [{ full_name: REPO, default_branch: "main" }] });
      const base = `/repos/${REPO}`;
      if (path === `${base}/labels`)
        return reply(request.method === "POST" ? {} : [{ name: "bug" }], 201);
      if (path === `${base}/issues/comments`) return reply(state.comments);
      if (path === `${base}/pulls/comments`) return reply([]);
      if (path === `${base}/pulls` && request.method === "GET") return reply(state.pulls);
      if (path === `${base}/pulls` && request.method === "POST") {
        state.created.push(body ?? {});
        return reply({ id: 1, number: 12, html_url: `https://github.test/${REPO}/pull/12` }, 201);
      }
      if (path === `${base}/issues`)
        return reply(
          url.searchParams.get("labels") === "flecten" ? state.labelled : state.newIssues,
        );
      if (path.endsWith("/check-runs") && path.startsWith(`${base}/commits/`))
        return reply({ check_runs: state.checks });
      if (path.startsWith(`${base}/actions/jobs/`)) {
        state.log.push({ method: request.method, path, status: 200 });
        return new Response("compiling\nFAIL parser.test.ts: expected 1 got 2\n");
      }
      if (request.method === "PUT" && path.endsWith("/labels")) return reply([]);
      if (path === `${base}/issues/7`) return reply(issue(7, { pull_request: {} }));
      if (path === `${base}/issues/9`)
        return reply(issue(9, { body: "It crashes when I open it." }));
      if (
        request.method === "GET" &&
        path.startsWith(`${base}/issues/`) &&
        !path.includes("/", base.length + 8)
      )
        return reply(issue(Number(path.split("/").pop()), { body: "Please look at this." }));
      if (path === `${base}/pulls/7`)
        return reply({
          ...issue(7),
          head: { ref: "parser", sha: "a".repeat(40), repo: { full_name: REPO } },
          base: { ref: "main", sha: "b".repeat(40), repo: { full_name: REPO } },
          changed_files: 1,
          ...state.detail,
        });
      if (path === `${base}/pulls/7` && request.method === "PATCH")
        return reply({
          ...issue(7),
          body: String(body?.body),
          head: { ref: "parser", sha: "a".repeat(40), repo: { full_name: REPO } },
          base: { ref: "main", sha: "b".repeat(40), repo: { full_name: REPO } },
        });
      if (path === `${base}/pulls/5`)
        return reply({
          ...issue(5),
          state: "closed",
          merged_at: when(-5),
          head: { ref: "fix", sha: "c".repeat(40), repo: { full_name: REPO } },
          base: { ref: "main", sha: "b".repeat(40), repo: { full_name: REPO } },
        });
      if (path === `${base}/pulls/7/files`) return reply([{ filename: "src/parser.ts" }]);
      if (path === `${base}/issues/9/events`)
        return reply([
          {
            event: "labeled",
            actor: user("alice"),
            label: { name: "flecten" },
            created_at: when(3),
          },
        ]);
      if (path.startsWith(`${base}/collaborators/`))
        return reply({ permission: state.permissions[path.split("/")[5] ?? ""] ?? "none" });
      if (request.method === "POST" && path.endsWith("/comments")) {
        const id = state.next++;
        state.posted.set(id, String(body?.body));
        return reply(
          { id, html_url: `https://github.test/${REPO}/issues/7#issuecomment-${id}` },
          201,
        );
      }
      if (request.method === "PATCH" && path.startsWith(`${base}/issues/comments/`)) {
        const id = Number(path.split("/").pop());
        state.posted.set(id, String(body?.body));
        return reply({ id, html_url: "https://github.test/x" });
      }
      state.log.push({ method: request.method, path, status: 404 });
      return new Response("{}", { status: 404 });
    },
  });
  return { state, url: `http://127.0.0.1:${server.port}`, stop: () => server.stop(true) };
}

export const call = (name: string, args: unknown): ModelEvent[] => [
  { type: "tool_call", name, id: crypto.randomUUID(), args },
  { type: "done", reason: "tool_use" },
];
export const end: ModelEvent[] = [
  { type: "text", delta: "Done." },
  { type: "done", reason: "end" },
];

export async function git(cwd: string, ...args: string[]) {
  const run = Bun.spawn(["git", ...args], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
    env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null" },
  });
  const [out, code] = await Promise.all([new Response(run.stdout).text(), run.exited]);
  if (code !== 0)
    throw new Error(`git ${args.join(" ")} failed: ${await new Response(run.stderr).text()}`);
  return out.trim();
}

export async function withEnvironment<T>(profile: string, api: string, run: () => Promise<T>) {
  const names = [
    "FLECTEN_PROFILE",
    "FLECTEN_CONFIG",
    "FLECTEN_LINES",
    "FLECTEN_SECRET_BACKEND",
    "FLECTEN_GITHUB_API",
    "FLECTEN_GITHUB_GIT",
    "FLECTEN_SANDBOX_HOME",
  ];
  const before = names.map((name) => process.env[name]);
  Object.assign(process.env, {
    FLECTEN_PROFILE: profile,
    FLECTEN_LINES: "1",
    FLECTEN_SECRET_BACKEND: "file",
    FLECTEN_GITHUB_API: api,
    FLECTEN_SANDBOX_HOME: join(profile, "sandbox-home"),
  });
  delete process.env.FLECTEN_CONFIG;
  try {
    return await run();
  } finally {
    names.forEach((name, i) => {
      const value = before[i];
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    });
  }
}

export async function project(profile: string) {
  const path = join(profile, "project");
  await mkdir(path);
  await git(path, "init", "-b", "main");
  await git(path, "config", "user.email", "me@example.test");
  await git(path, "config", "user.name", "Me");
  await writeFile(join(path, "a.txt"), "one\n");
  await git(path, "add", ".");
  await git(path, "commit", "-m", "first");
  await git(path, "remote", "add", "origin", `https://github.com/${REPO}.git`);
  selectProject(profile, path);
  return path;
}

export async function start(profile: string, scripts: ModelEvent[][], server?: { url: string }) {
  const config = join(profile, "project-config.json");
  await Bun.write(config, JSON.stringify({ lines: { enabled: false } }));
  // A server daemon keeps its own Lines home: webhooks reach the line through it.
  if (server)
    await Bun.write(
      join(profile, "remote/config.json"),
      JSON.stringify({ enabled: true, port: Number(new URL(server.url).port) }),
      { createPath: true },
    );
  const daemon = await startDaemon({
    profile,
    runtime: FAKE_RUNTIME,
    ...(server ? { server: true, port: 0 } : {}),
    env: {
      PATH: process.env.PATH,
      HOME: profile,
      ...(server ? { FLECTEN_SERVER_URL: server.url } : { FLECTEN_CONFIG: config }),
    },
  });
  const model = scriptedProvider(scripts);
  await mkdir(join(profile, "lines"), { recursive: true });
  const app = await createAppService(join(profile, "lines"), null, undefined, model);
  return { daemon, app, model };
}
