import { productEnv } from "../../shared/environment.cjs";
import { Atlas } from "../atlas/atlas";
import { loadConfig, saveConfig } from "../config/load";
import type { HarnessConfig } from "../config/schema";
import type { SessionOptions } from "../core/session/session";
import { LinesRuntime } from "../lines/runtime";
import { PermissionEngine } from "../security/permissions";
import type { SkillActivations, SkillFinder } from "../skills/tool";
import { AgentHost } from "./agent/host";
import { appInfo } from "./app-info";
import { appBrowser } from "./browser-handlers";
import { chatGptService, forgetRemovedChatGpt, openChatGpt } from "./chatgpt-service";
import { type ChatService, chatService, ledCaps } from "./chats/service";
import { childRuntime } from "./child-runtime";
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
import { gitRuntime, hasRemote } from "./git-runtime";
import { trustedHookTest } from "./hook-test";
import { IdeTerminal } from "./ide-terminal";
import { linesPolicyOf } from "./lines-policy";
import { projectMemory } from "./memory";
import { messageBranches } from "./message-branches";
import { hydrateModels } from "./model-families";
import { moduleService } from "./modules";
import { permissionAuthority } from "./permission-authority";
import { ruleMemory } from "./permission-persistence";
import { projectTrust, saveProjectTrust } from "./project-trust";
import { hasConfiguredHooks, PromptStability } from "./prompt-stability";
import { providerAutoRefresh } from "./provider-auto-refresh";
import { providerOps } from "./provider-ops";
import { configSecrets } from "./provider-secrets";
import { RunSpend } from "./run-spend";
import { slashCommands } from "./service-commands";
import { appDisposal } from "./service-dispose";
import {
  createSerializer,
  kineticRunFlags,
  osSandboxFor,
  resumeInterruptedSessions,
  sandboxFor,
} from "./service-policy";
import { settingsActions } from "./service-settings";
import type { AppInfo, AppService } from "./service-types";
import { approvalTimeout, runBudgets, systemPrompt, terminalSettings } from "./session-config";
import { savedSessions, sessionRetention } from "./session-history";
import {
  chooseModel,
  configuredProvider,
  sessionModelOptions,
  sessionModelTools,
} from "./session-model-options";
import { sessionModels } from "./session-models";
import { SessionPool } from "./session-pool";
import { openSession } from "./session-restore";
import { SessionStorage } from "./session-storage";
import { CheckpointStore, pruneCheckpoints, ShellSnapshots } from "./shell-checkpoints";
import { skillService } from "./skill-service";
import { SmallTasksRuntime } from "./small-tasks";
import { subagentModelFactory } from "./subagent-models";
import { translationOptions } from "./translation";
import { createTwin } from "./twin-factory";
import { voiceService } from "./voice";
import { vrScenes } from "./vr-scene";

export { providerFromCatalog } from "../providers/catalog";
export type * from "./service-types";
export async function createAppService(
  cwd: string,
  projectRoot: string | null = cwd,
  onRefresh?: () => void,
  linesProvider?: import("../providers/types").ModelProvider,
): Promise<AppService> {
  if (process.env.FLECTEN_LINES === "1") projectRoot = null;
  let config: HarnessConfig = await loadConfig(cwd, productEnv("CONFIG"));
  const voice = voiceService(() => config);
  const ideTerminal = new IdeTerminal(cwd, () => terminalSettings(config));
  const browser = appBrowser(projectRoot ?? cwd);
  const language = translationOptions();
  const atlas = new Atlas(cwd, projectRoot);
  const memory = projectMemory(cwd, () => configSecrets(config));
  const checkpoints = new CheckpointStore({ cwd });
  const trustRequired = projectRoot !== null;
  let trustState = projectTrust(cwd, projectRoot);
  let trusted = trustState === "trusted";
  const [, , skills, authority] = await Promise.all([
    hydrateModels(config, cwd),
    memory.port.list().catch(() => undefined),
    discoverAppSkills(cwd, config, projectRoot),
    permissionAuthority(cwd, config),
    checkpoints.init().catch(() => undefined),
    openChatGpt(cwd),
  ]);
  const skillActivations: SkillActivations = new Map();
  const findSkills: SkillFinder = (...need) => skillRuntime.find(...need);
  const skillAccess = { skillActivations, findSkills };
  let extensions: AppExtensions = withSkills(
    deferredExtensions(skills, skillAccess),
    activeSkills(skills, trusted),
  );
  const extensionQueue = createSerializer();
  const settings = () => config;
  const extensionControl = extensionRuntime(cwd, () => extensions, refreshExtensions, settings);
  const connectExtensions = () =>
    createExtensions(cwd, config, extensionControl.options, skillAccess, projectRoot);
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
    trusted ? connectExtensions() : Promise.resolve(extensions),
    modules.runtime.project.prepare(new AbortController().signal),
  ]);
  extensions = loadedExtensions;
  const projectPulls = projectRoot && (await hasRemote(projectRoot)) ? () => pulls : undefined;
  // Chats lead chats only where a person can open them: not in Lines or a headless run.
  const leads = process.env.FLECTEN_LINES !== "1" && process.env.FLECTEN_CLI_HEADLESS !== "1";
  const agentHost = new AgentHost();
  let chats: ChatService | undefined;
  const projectChats = leads ? () => chats : undefined;
  const buildTools = () =>
    registryFor(
      () => extensions,
      config,
      modules.runtime.tool,
      atlas,
      projectPulls,
      projectChats,
      leads ? agentHost : undefined,
      browser.tools,
    );
  let tools = buildTools();
  const writes = createSerializer();
  const serialized = writes.run;
  const permissions = new PermissionEngine({
    ...authority,
    lines: linesPolicyOf(cwd, config),
    onRemember: ruleMemory(cwd, serialized, {
      config: () => config,
      replace: (next) => {
        config = next;
      },
    }),
  });
  const caps = await ledCaps(cwd, permissions);
  let sandbox = sandboxFor(config, cwd);
  let osSandbox = osSandboxFor(config, cwd);
  const pruning = pruneCheckpoints(checkpoints, config).catch(() => undefined);
  const shell = new ShellSnapshots(cwd, checkpoints, projectRoot !== null);
  shell.configure(config);
  let { provider, configError } = configuredProvider(config);
  const { review, subagentsFor } = childRuntime(logs, {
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
  let subagents = subagentsFor();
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

  async function refreshExtensionState(explicit = false, target?: string): Promise<void> {
    repoMapReady = true;
    await modules.runtime.project.prepare(new AbortController().signal);
    if (trusted && !(await extensionControl.apply())) {
      await extensions.dispose();
      extensions = await connectExtensions();
    }
    const discovery = await discoverAppSkills(cwd, config, projectRoot);
    extensions = withSkills(extensions, activeSkills(discovery, trusted));
    tools = buildTools();
    subagents = subagentsFor();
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

  function refreshExtensions(explicit = false, target?: string): Promise<void> {
    return extensionQueue.run(() => refreshExtensionState(explicit, target));
  }

  const liveOptions = (sessionId?: string) => {
    const current = models.config(config, sessionId);
    return {
      ...sessionModelOptions(current, current === config ? provider : undefined),
      modules: modules.runtime,
      skills: skillRuntime.scout,
      language: models.conversation(config, sessionId) ? undefined : language(current),
      subagentRunnerFactory: subagentModelFactory(subagents.factory, current),
      secrets: () => configSecrets(config),
      tools: sessionModelTools(current, tools),
      ...promptStability.fields(promptStability.current(sessionId, prompt)),
      limits: config.tools,
      loop: config.loop,
      ...kineticRunFlags(projectRoot),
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
      ...caps.options(current, sessionId),
      ...extensionControl.sessionOptions,
    } satisfies Partial<SessionOptions>;
  };
  const sessionOptions = (sessionId?: string): SessionOptions => ({
    cwd,
    ...liveOptions(sessionId),
    checkpoints,
    ...logs.sessionFiles(skillActivations, permissions),
    expandPrompt: commands.expand,
    takeSummaryContext: (id) => pool.takeSummaryContext(id),
  });
  const pool: SessionPool = new SessionPool({
    atlas,
    maxActive: () => config.sessions?.maxConcurrent ?? 4,
    onEvict: async (id) => void (await Promise.all([logs.close(id), browser.closeSession(id)])),
    beforeRun: async (sessionId) => {
      await extensionControl.settled();
      if (lines) return;
      await refreshExtensions(false, sessionId);
      void dictionary.refresh();
    },
    secrets: () => configSecrets(config),
    create: (id) =>
      openSession(id, {
        lines,
        logs,
        models,
        sessionOptions,
        twin,
        projectRoot,
        promptStability,
        config: () => caps.config(config, id),
        sections: () => extensions.sections,
        repoMap: () => repoMapReady,
      }),
  });
  const vr = vrScenes(pool, (id) => models.config(config, id));
  const spend = new RunSpend();
  const smallTasks = new SmallTasksRuntime({
    config: () => config,
    logs,
    publish: (event) => pool.publish(event),
  });
  const skillRuntime = skillService({
    cwd,
    config: () => config,
    models,
    skills: () => extensions.skills.skills,
    activations: skillActivations,
    permissions: () => permissions,
    logs,
    publish: (event) => pool.publish(event),
  });
  async function forgetChat(id: string): Promise<void> {
    promptStability.forget(id);
    models.forget(id);
    spend.delete(id);
    await Promise.all([pulls?.forget(id), chats?.forget(id), browser.closeSession(id)]);
  }
  const policy = () => (lines ? undefined : config.sessions);
  const retention = sessionRetention(cwd, policy, pool, logs, forgetChat);
  pool.subscribe((event) => {
    spend.note(event);
    models.note(event);
    if (lines) return;
    smallTasks.note(event);
    skillRuntime.scout.note(event);
    promptStability.note(event, prompt);
  });
  const info = (sessionId?: string): AppInfo => ({
    ...appInfo({
      cwd,
      projectRoot: lines ? cwd : projectRoot,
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
    const next = await permissionAuthority(cwd, config);
    permissions.replaceRules({ ...next, lines: linesPolicyOf(cwd, config) });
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
      const before = config;
      await saveConfig(cwd, next, { clearSecrets });
      config = await hydrateModels(await loadConfig(cwd, productEnv("CONFIG")), cwd);
      await forgetRemovedChatGpt(before, config);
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
  const canResume = () => trusted && !configError && config.sessions?.autoResume !== false;
  const setProjectTrust = async (decision: "trusted" | "untrusted") => {
    if (projectRoot === null || (decision === "trusted" && trusted)) return info();
    if (decision === "untrusted" && pool.activity().some((s) => s.running))
      throw new Error("Stop running sessions before changing project trust.");
    saveProjectTrust(cwd, projectRoot, decision);
    trustState = decision;
    trusted = decision === "trusted";
    if (!trusted) {
      await extensions.dispose();
      extensions = deferredExtensions(extensions.skills, skillAccess);
    }
    await refreshExtensions();
    return info();
  };

  const lines: LinesRuntime | undefined =
    process.env.FLECTEN_LINES === "1"
      ? await new LinesRuntime({
          cwd,
          pool,
          logs,
          atlas,
          catalog: modules.runtime.catalog,
          sessionOptions,
          config: () => config,
          provider: linesProvider,
          change: (settings) => commit(() => ({ ...config, lines: settings })),
        }).init()
      : undefined;
  const { git, pulls } =
    lines || projectRoot === null
      ? {}
      : gitRuntime({ cwd, pool, smallTasks, trusted: () => trusted, config: () => config });
  if (leads)
    chats = chatService({
      cwd,
      pool,
      logs,
      models,
      config: () => config,
      trusted: () => trusted,
      smallTasks,
      git,
      caps,
    });
  extensionControl.listen(commit);
  return {
    agentHost,
    lines,
    git,
    pulls,
    chats,
    atlas,
    memory: memory.port,
    twin,
    dictionary,
    review,
    modules,
    voice,
    chatgpt: chatGptService({ config: () => config, commit, broken: () => configError, onRefresh }),
    vr,
    ideTerminal,
    browser,
    testHook: trustedHookTest(cwd, () => ({ trusted, config })),
    extensions: extensionControl,
    skillCards: skillRuntime.cards,
    reloadSkills: () => refreshExtensions().then(() => extensionControl.skills()),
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
      chooseModel({ models, pool, options: liveOptions, info }),
      () =>
        subagents.registry.list().map(({ id, name, description }) => ({ id, name, description })),
    ),
    flushSessionIndex: () => pool.flush().then(() => logs.indexed()),
    ...savedSessions(retention, pool, logs, forgetChat),
    ...messageBranches(pool, logs, sessionOptions, atlas),
    renameSession: (id, title) => smallTasks.renameSession(id, title),
    ...providers,
    acceptTrust: () => setProjectTrust("trusted"),
    rejectTrust: () => setProjectTrust("untrusted"),
    resumeInterrupted: () => resumeInterruptedSessions(cwd, config, logs, pool, canResume, chats),
    dispose: appDisposal({
      lines,
      review,
      smallTasks,
      skillRuntime,
      providerRefresh,
      retention,
      git,
      pulls,
      chats,
      atlas,
      voice,
      vr,
      extensionControl,
      twin,
      ideTerminal,
      browser,
      pool,
      models,
      writes,
      shell,
      pruning,
      logs,
      modules,
      providers,
      extensions: () => extensions,
    }),
  };
}
