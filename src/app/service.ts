import { productEnv } from "../../shared/environment.cjs";
import { loadConfig, saveConfig } from "../config/load";
import type { HarnessConfig } from "../config/schema";
import type { SessionOptions } from "../core/session/session";
import { catalogStatus, providerFromCatalog, syncCatalog } from "../providers/catalog";
import { discoverProvider } from "../providers/discovery";
import { inspectProviderGateway } from "../providers/gateway-detection";
import { PermissionEngine } from "../security/permissions";
import type { PermissionRule } from "../security/types";
import type { SkillActivations } from "../skills/tool";
import { loadSessionMedia, saveSessionMedia } from "../store/attachments";
import { sessionPaths } from "../store/paths";
import { saveQueue } from "../store/queue";
import { appInfo } from "./app-info";
import { createConversation } from "./conversation";
import { conversationOptions } from "./conversation-options";
import { projectDictionary } from "./dictionary";
import { extensionRuntime } from "./extension-runtime";
import {
  type AppExtensions,
  activeSkills,
  createExtensions,
  deferredExtensions,
  discoverAppSkills,
  registryFor,
  withSkills,
} from "./extensions";
import { testHook } from "./hook-test";
import { IdeTerminal } from "./ide-terminal";
import { projectMemory } from "./memory";
import { messageBranches } from "./message-branches";
import { moduleService } from "./modules";
import { permissionAuthority } from "./permission-authority";
import { configWithRememberedRules } from "./permission-persistence";
import { projectTrust, saveProjectTrust } from "./project-trust";
import { hasConfiguredHooks, PromptStability } from "./prompt-stability";
import { providerAutoRefresh } from "./provider-auto-refresh";
import { providerOps } from "./provider-ops";
import { configSecrets } from "./provider-secrets";
import { hydrateActiveModel } from "./provider-state";
import { autoResumable, markInterrupted } from "./recovery";
import { reviewService } from "./review/service";
import { RunSpend } from "./run-spend";
import { RESUME_PROMPT, slashCommands } from "./service-commands";
import { osSandboxFor, sandboxFor } from "./service-policy";
import { settingsActions } from "./service-settings";
import type { AppInfo, AppService } from "./service-types";
import { approvalTimeout, runBudgets, systemPrompt, terminalSettings } from "./session-config";
import { sessionRetention } from "./session-history";
import {
  configuredProvider,
  sessionModelOptions,
  sessionModelTools,
} from "./session-model-options";
import { sessionModels } from "./session-models";
import { sessionPages } from "./session-pages";
import { SessionPool } from "./session-pool";
import { sessionModelHistory } from "./session-replay";
import { restoredSession } from "./session-restore";
import { SessionStorage } from "./session-storage";
import { CheckpointStore, pruneCheckpoints, ShellSnapshots } from "./shell-checkpoints";
import { createSingleSession } from "./single-session";
import { SmallTasksRuntime } from "./small-tasks";
import { subagentChildRunner } from "./subagent-child";
import { subagentModelFactory } from "./subagent-models";
import { appSubagents, subagentToolCatalog } from "./subagents";
import { translationOptions } from "./translation";
import { createTwin } from "./twin-factory";
import { voiceService } from "./voice";
import { runWebSearchTest } from "./web-search-ops";

export type * from "./service-types";
export async function createAppService(
  cwd: string,
  projectRoot: string | null = cwd,
  onRefresh?: () => void,
): Promise<AppService> {
  let config: HarnessConfig = await loadConfig(cwd, productEnv("CONFIG"));
  const voice = voiceService(() => config);
  const ideTerminal = new IdeTerminal(cwd, () => terminalSettings(config));
  const language = translationOptions();
  const memory = projectMemory(cwd, () => configSecrets(config));
  const checkpoints = new CheckpointStore({ cwd });
  const trustRequired = projectRoot !== null;
  let trustState = projectTrust(cwd, projectRoot);
  let trusted = trustState === "trusted";
  const [, , skills, authority] = await Promise.all([
    hydrateActiveModel(config, cwd).catch(() => undefined),
    memory.port.list().catch(() => undefined),
    discoverAppSkills(cwd, config, projectRoot),
    permissionAuthority(cwd, config),
    checkpoints.init().catch(() => undefined),
  ]);
  const skillActivations: SkillActivations = new Map();
  let extensions: AppExtensions = withSkills(
    { ...deferredExtensions(skills), skillActivations },
    activeSkills(skills, trusted),
  );
  let extensionRefresh: Promise<void> = Promise.resolve();
  const extensionControl = extensionRuntime(cwd, () => extensions, refreshExtensions);
  let mcpConfiguration = trusted ? JSON.stringify(config.mcp) : undefined;
  const modules = moduleService(
    cwd,
    () => config,
    () => trusted,
    commit,
    extensionControl,
  );
  const logs = new SessionStorage(
    cwd,
    () => configSecrets(config),
    () => modules.runtime.services(),
    () => modules.runtime.project.prepare(new AbortController().signal),
  );
  const models = sessionModels(logs);
  const [dictionary, loadedExtensions] = await Promise.all([
    projectDictionary(cwd, memory.port, () => configSecrets(config)),
    trusted
      ? createExtensions(cwd, config, extensionControl.options, skillActivations, projectRoot)
      : Promise.resolve(extensions),
    modules.runtime.project.prepare(new AbortController().signal),
  ]);
  extensions = loadedExtensions;
  let tools = registryFor(() => extensions, config, modules.runtime.tool);
  let writes: Promise<unknown> = Promise.resolve();
  function serialized<T>(task: () => Promise<T>): Promise<T> {
    const next = writes.then(task, task);
    writes = next.catch(() => undefined);
    return next;
  }
  function rememberRule(rules: readonly PermissionRule[], signal: AbortSignal): Promise<void> {
    return serialized(async () => {
      signal.throwIfAborted();
      const next = configWithRememberedRules(config, rules);
      if (!next) return;
      await saveConfig(cwd, next, { signal });
      config = next;
    });
  }
  const permissions = new PermissionEngine({ ...authority, onRemember: rememberRule });
  let sandbox = sandboxFor(config, cwd);
  let osSandbox = osSandboxFor(config, cwd);
  const pruning = pruneCheckpoints(checkpoints, config).catch(() => undefined);
  const shell = new ShellSnapshots(cwd, checkpoints, projectRoot !== null);
  shell.configure(config);
  let { provider, configError } = configuredProvider(config);
  const runChild = subagentChildRunner({
    modules: modules.runtime,
    memory: memory.port,
    dictionary: { list: async () => (await dictionary.list()).entries },
    cwd,
    projectRoot,
    config: () => config,
    provider: () => provider,
    tools: () => tools,
    trusted: () => trusted,
    checkpoints,
    shellCheckpoints: () => shell.service,
    sandbox: () => sandbox,
    osSandbox: () => osSandbox,
  });
  const review = reviewService({
    cwd,
    config: () => config,
    runChild,
    sessions: { list: (options) => logs.list(options), read: (id) => logs.read(id) },
  });
  const subagentsFor = () =>
    appSubagents(
      cwd,
      trusted && projectRoot !== null,
      tools,
      runChild,
      config.subagents?.dirs ?? [],
    );
  let subagents = subagentsFor();
  subagentToolCatalog(tools, subagents);
  const [twin, initialPrompt] = await Promise.all([
    createTwin(cwd, { config: () => config, provider: () => provider }),
    systemPrompt(cwd, config, extensions.sections, tools, undefined, projectRoot, {
      repoMap: false,
    }),
  ]);
  let prompt = initialPrompt;
  let repoMapReady = false;
  const promptStability = new PromptStability(prompt, tools);
  const commands = slashCommands(
    cwd,
    () => extensions.skills.skills,
    () => config.commands?.dirs ?? [],
    projectRoot !== null,
  );

  function refreshExtensions(explicit = false, target?: string): Promise<void> {
    const task = () => refreshExtensionState(explicit, target);
    const next = extensionRefresh.then(task, task);
    extensionRefresh = next.catch(() => undefined);
    return next;
  }

  async function refreshExtensionState(explicit = false, target?: string): Promise<void> {
    repoMapReady = true;
    await modules.runtime.project.prepare(new AbortController().signal);
    const nextMcp = JSON.stringify(config.mcp);
    if (trusted && nextMcp !== mcpConfiguration) {
      await extensions.dispose();
      extensions = await createExtensions(
        cwd,
        config,
        extensionControl.options,
        skillActivations,
        projectRoot,
      );
      mcpConfiguration = nextMcp;
    }
    const discovery = await discoverAppSkills(cwd, config, projectRoot);
    extensions = withSkills(extensions, activeSkills(discovery, trusted));
    tools = registryFor(() => extensions, config, modules.runtime.tool);
    subagents = subagentsFor();
    subagentToolCatalog(tools, subagents);
    const reuseGit = promptStability.frozen(target);
    const build = (git: boolean) =>
      systemPrompt(cwd, config, extensions.sections, tools, undefined, projectRoot, { git });
    prompt = await build(!reuseGit);
    const forcePrompt = promptStability.beginRefresh(prompt, tools, explicit);
    if (forcePrompt && reuseGit) prompt = await build(true);
    pool.update((id) => ({
      tools: sessionModelTools(models.config(config, id), tools),
      ...promptStability.fields(promptStability.resolve(id, prompt, forcePrompt)),
      hooks: (trusted && hasConfiguredHooks(config.hooks)
        ? config.hooks
        : undefined) as typeof config.hooks,
      subagentRunnerFactory: subagentModelFactory(subagents.factory, models.config(config, id)),
    }));
  }

  const liveOptions = (sessionId?: string) => {
    const current = models.config(config, sessionId);
    const benchmark = process.env.FLECTEN_BENCHMARK === "1";
    const critic =
      process.env.FLECTEN_NO_CRITIC !== "1" && (benchmark || process.env.FLECTEN_CRITIC === "1");
    return {
      ...sessionModelOptions(current, current === config ? provider : undefined),
      modules: modules.runtime,
      language: models.conversation(config, sessionId) ? undefined : language(current),
      subagentRunnerFactory: subagentModelFactory(subagents.factory, current),
      secrets: () => configSecrets(config),
      tools: sessionModelTools(current, tools),
      ...promptStability.fields(promptStability.current(sessionId, prompt)),
      limits: config.tools,
      loop: config.loop,
      preflight: projectRoot !== null,
      shadowVerify: projectRoot !== null,
      critic,
      turnMeter: benchmark,
      ...(trusted && hasConfiguredHooks(config.hooks) ? { hooks: config.hooks } : {}),
      permissions,
      approvalTimeoutMs: approvalTimeout(config),
      budgets: runBudgets(config),
      sandbox,
      osSandbox,
      security: () => ({ sandbox, osSandbox }),
      terminal: terminalSettings(config),
      onTerminalLifecycle: (event) =>
        ideTerminal.attachAgentLifecycle(event, configSecrets(config)),
      shellCheckpoints: shell.service,
      memory: memory.port,
      dictionary: { list: async () => (await dictionary.list()).entries },
      ...(config.webSearch ? { webSearch: config.webSearch } : {}),
    } satisfies Partial<SessionOptions>;
  };

  const sessionOptions = (sessionId?: string): SessionOptions => ({
    cwd,
    ...liveOptions(sessionId),
    checkpoints,
    pages: sessionPages(cwd, logs, () => configSecrets(config)),
    expandPrompt: commands.expand,
    takeSummaryContext: (id) => pool.takeSummaryContext(id),
    logDir: (sessionId) => sessionPaths(cwd, sessionId).logs,
    loadHistory: (sessionId) =>
      sessionModelHistory(cwd, sessionId, skillActivations, logs, permissions),
    saveMedia: (sessionId, parts) => saveSessionMedia(cwd, sessionId, parts),
    loadMedia: (sessionId, refs) => loadSessionMedia(cwd, sessionId, refs),
    saveQueue: (sessionId, queue) => saveQueue(cwd, sessionId, queue),
    onEvent: (event) => logs.persist(event),
  });
  const pool: SessionPool = new SessionPool({
    maxActive: () => config.sessions?.maxConcurrent ?? 4,
    onEvict: (id) => logs.close(id),
    beforeRun: async (sessionId) => {
      await refreshExtensions(false, sessionId);
      void dictionary.refresh();
    },
    secrets: () => configSecrets(config),
    async create(sessionId) {
      if (sessionId) await models.load(sessionId);
      const options = {
        ...sessionOptions(sessionId),
        ...(await restoredSession(cwd, sessionId, logs)),
      };
      const events = sessionId ? await logs.read(sessionId) : [];
      if (models.conversation(config, sessionId)) {
        return createConversation(options, {
          events,
          twin,
          configure: (current, execute) =>
            conversationOptions(
              current,
              config,
              extensions.sections,
              execute,
              projectRoot,
              models.choice(current.sessionId ?? sessionId),
              promptStability,
              repoMapReady ? undefined : false,
            ),
        });
      }
      return createSingleSession({ ...options, twin }, events);
    },
  });

  const spend = new RunSpend();
  const smallTasks = new SmallTasksRuntime({
    config: () => config,
    logs,
    publish: (event) => pool.publish(event),
  });
  const retention = sessionRetention(
    cwd,
    () => config.sessions,
    pool,
    logs,
    (id) => spend.delete(id),
  );
  pool.subscribe((event) => {
    spend.note(event);
    models.note(event);
    smallTasks.note(event);
    promptStability.note(event, prompt);
  });

  const info = (sessionId?: string): AppInfo => ({
    ...appInfo({
      cwd,
      projectRoot,
      config: models.config(config, sessionId),
      cost: spend.get(sessionId ?? pool.getSessionId())?.cost,
      trustRequired,
      trusted,
      trustState,
      extensions,
      memoryRecords: memory.count,
      prompt: prompt.stamp,
      shell: shell.state,
      configError,
    }),
    ...(sessionId ? { sessionId } : {}),
  });

  async function apply(): Promise<void> {
    ({ provider, configError } = configuredProvider(config));
    permissions.replaceRules(await permissionAuthority(cwd, config));
    sandbox = sandboxFor(config, cwd);
    osSandbox = osSandboxFor(config, cwd);
    tools.setLimits(config.tools);
    shell.configure(config);
    await refreshExtensions();
    pool.update(liveOptions);
  }
  function commit(next: HarnessConfig | (() => HarnessConfig), clearSecrets: string[] = []) {
    return serialized(async () => {
      if (typeof next === "function") {
        next = next();
        if (next === config) return;
      }
      await saveConfig(cwd, next, { clearSecrets });
      config = await loadConfig(cwd, productEnv("CONFIG"));
      await apply();
    });
  }
  const providers = providerOps({
    cwd,
    config: () => config,
    commit: (next) => commit(next),
    info,
  });

  const providerRefresh = providerAutoRefresh({ cwd, config: () => config, commit, onRefresh });

  async function acceptTrust() {
    if (projectRoot === null || trusted) return info();
    saveProjectTrust(cwd, projectRoot, "trusted");
    trustState = "trusted";
    trusted = true;
    await refreshExtensions();
    return info();
  }

  async function rejectTrust() {
    if (projectRoot === null) return info();
    if (pool.activity().some((session) => session.running))
      throw new Error("Stop running sessions before changing project trust.");
    saveProjectTrust(cwd, projectRoot, "untrusted");
    trustState = "untrusted";
    trusted = false;
    await extensions.dispose();
    extensions = { ...deferredExtensions(extensions.skills), skillActivations };
    mcpConfiguration = undefined;
    await refreshExtensions();
    return info();
  }

  return {
    twin,
    dictionary,
    review,
    modules,
    voice,
    ideTerminal,
    testHook: (input) => {
      if (!trusted) throw new Error("Accept project trust before running hooks");
      return testHook(cwd, config, input);
    },
    extensions: extensionControl,
    async reloadSkills() {
      await refreshExtensions();
      return extensionControl.skills();
    },
    session: pool,
    info,
    async listCommands() {
      await refreshExtensions();
      return commands.list();
    },
    ...settingsActions(
      () => config,
      commit,
      info,
      async (input) => {
        const event = await models.select(input.sessionId, input);
        pool.updateSession(input.sessionId, liveOptions(input.sessionId));
        pool.publish(event);
        return info(input.sessionId);
      },
      () =>
        subagents.registry.list().map(({ id, name, description }) => ({ id, name, description })),
    ),
    inspectProvider: (baseUrl) => inspectProviderGateway(baseUrl),
    discover: (input) => discoverProvider(cwd, input),
    listSessions: async (options) => (await retention.maintain(), logs.list(options)),
    searchSessions: async (query, options) => (
      await retention.maintain(), logs.list({ ...options, query })
    ),
    readSession: (id) => logs.read(id),
    ...messageBranches(pool, logs, sessionOptions),
    renameSession: (id, title) => smallTasks.renameSession(id, title),
    async deleteSession(id, input) {
      if (!(input === true || (typeof input === "object" && input.confirm === true)))
        throw new Error("delete requires confirm: true");
      if (pool.busy(id)) throw new Error("Stop the active run before deleting this task.");
      await pool.close(id);
      await logs.close(id);
      promptStability.forget(id);
      spend.delete(id);
      return logs.delete(id);
    },
    forkSession: (id, options) => logs.fork(id, options),
    test: providers.test,
    modelMetadata: providers.modelMetadata,
    registerDraft: providers.registerDraft,
    acceptTrust,
    rejectTrust,
    catalogList: providers.catalogList,
    catalogProvider: providers.catalogProvider,
    catalogStatus: () => catalogStatus(cwd),
    catalogSync: () => syncCatalog(cwd),
    probeModel: providers.probeModel,
    actualizeProvider: providers.actualizeProvider,
    testWebSearch: (input) => runWebSearchTest(input, config, cwd),
    async resumeInterrupted() {
      const runs = await markInterrupted(cwd, (event) => logs.persist(event), logs).catch(() => []);
      const resumable = autoResumable(config, runs).slice(0, config.sessions?.maxConcurrent ?? 4);
      for (const run of resumable) {
        void pool
          .send({ type: "run", prompt: RESUME_PROMPT, sessionId: run.sessionId, resumed: true })
          .catch(() => undefined);
      }
      return {
        interrupted: runs.map((r) => r.sessionId),
        resumed: resumable.map((r) => r.sessionId),
      };
    },
    async dispose() {
      await review.dispose();
      await smallTasks.dispose();
      await providerRefresh.dispose();
      await retention.settled();
      voice.dispose();
      await twin.dispose();
      await ideTerminal.dispose();
      extensionControl.close();
      await pool.dispose();
      await models.settled();
      await writes.catch(() => undefined);
      await Promise.all([shell.settled(), pruning]);
      await logs.closeAll();
      await modules.dispose();
      providers.clearDrafts();
      await extensions.dispose();
    },
  };
}

export { providerFromCatalog };
