import type { AccessMode, ActiveAccessMode } from "../../shared/access-mode";
import type { ProjectTrust } from "../../shared/project-index.cjs";
import type { TerminalProfile } from "../../shared/terminal";
import type { UpdateSettings } from "../../shared/update-settings.cjs";
import type {
  WebSearchProviderId,
  WebSearchProviderInfo,
  WebSearchTestResult,
} from "../../shared/web-search";
import type { SlashEntry } from "../commands/custom";
import type { HarnessConfig, ProviderConfig } from "../config/schema";
import type { PromptStamp } from "../core/prompt";
import type { Event, ReasoningEffort } from "../core/types";
import type { McpServerStatus } from "../mcp/session";
import type { CatalogProvider, CatalogStatus } from "../providers/catalog";
import type { DiscoverProtocol, DiscoverResult } from "../providers/discovery";
import type { ModelMetadata } from "../providers/model-metadata";
import type { ProbeResult } from "../providers/probe";
import type { SandboxDetection } from "../security/os-sandbox";
import type { SkillDiagnostic } from "../skills/schema";
import type { ForkSessionOptions, SessionListOptions, SessionSummary } from "../store/events/index";
import type { ProviderView } from "./provider-state";
import type { SessionPool } from "./session-pool";

export interface AppInfo {
  sessionId?: string;
  configPath?: string;
  cwd: string;
  projectRoot?: string | null;
  project: string;
  branch: string;
  user: string;
  provider: string;
  model: string;
  accessMode: ActiveAccessMode;
  contextWindow: number;
  maxOutputTokens: number;
  ui?: HarnessConfig["ui"];
  update: UpdateSettings;
  providers: ProviderView[];
  webSearch?: { provider: WebSearchProviderId; providers: WebSearchProviderInfo[] };
  images?: import("../../shared/image-generation").ImageServiceInfo[];
  reasoning?: ReasoningEffort;
  variant?: string;
  cost?: number;
  secretBackend: string;
  catalog?: CatalogStatus;
  configError?: string;
  trustRequired: boolean;
  trustAccepted: boolean;
  trustState: ProjectTrust;
  skills: {
    count: number;
    names: string[];
    diagnostics: SkillDiagnostic[];
  };
  mcp: {
    tools: number;
    servers: McpServerStatus[];
  };
  sandbox: {
    enabled: boolean;
    kind: SandboxDetection["kind"];
    available: boolean;
    reason: string;
    warning?: string;
  };
  memory: {
    records: number;
  };
  /** Version, hash and budget of the system prompt the next run uses. */
  system: PromptStamp;
  /** Snapshots around shell commands: ready, still indexing, off in settings, or broken. */
  shellCheckpoints: ShellCheckpointState;
  telemetry?: import("../../shared/telemetry").TelemetryStatus;
  onboardingRequired?: boolean;
}

export interface ShellCheckpointState {
  state: "ready" | "indexing" | "off" | "unavailable";
  reason?: string;
}

export interface SettingsPayload {
  config: HarnessConfig;
  info: AppInfo;
  subagentRoles?: Array<{ id: string; name: string; description: string }>;
  terminalProfiles?: TerminalProfile[];
}

export interface CatalogSummary {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKeyEnv?: string;
  modelCount: number;
}

export interface SaveSettingsInput {
  config: unknown;
  baseline?: unknown;
  clearApiKeys?: string[];
}

export interface ModelChoiceInput {
  sessionId?: string;
  provider: string;
  model: string;
  reasoning?: ReasoningEffort;
  variant?: string;
}

export interface AppService {
  /** Lets the tools of an agent run app commands and act in the open window. */
  agentHost: import("./agent/host").AgentHost;
  /** Schedules and wake-ups; the sidecar of an open app adds them. */
  schedules?: import("./schedule/service").ScheduleService | undefined;
  lines?: import("../lines/runtime").LinesRuntime | undefined;
  atlas: import("../atlas/atlas").Atlas;
  git?: ReturnType<typeof import("./git-service").gitService> | undefined;
  pulls?: ReturnType<typeof import("./pull-service").pullService> | undefined;
  chats?: import("./chats/service").ChatService | undefined;
  memory: import("../core/memory/types").MemoryPort;
  twin: Awaited<ReturnType<typeof import("./twin").projectTwin>>;
  dictionary: Awaited<ReturnType<typeof import("./dictionary").projectDictionary>>;
  /** Code review runs: targets, read-only reviewers, verification, saved results. */
  review: import("./review/service").ReviewService;
  modules: ReturnType<typeof import("./modules").moduleService>;
  ideTerminal: import("./ide-terminal").IdeTerminal;
  browser: import("./browser-handlers").AppBrowser;
  testHook(input: unknown): ReturnType<typeof import("./hook-test").testHook>;
  extensions: import("./extension-runtime").ExtensionRuntime;
  /** Selection metadata for skills, written only when the user starts it. */
  skillCards: import("./skill-cards").SkillCards;
  reloadSkills(): ReturnType<import("./extension-runtime").ExtensionRuntime["skills"]>;
  vr: ReturnType<typeof import("./vr-scene").vrScenes>;
  voice: ReturnType<typeof import("./voice").voiceService>;
  chatgpt: ReturnType<typeof import("./chatgpt-service").chatGptService>;
  /** Every task has its own handle; commands name their session or go to the focused one. */
  session: SessionPool;
  info(sessionId?: string): AppInfo;
  /** Custom slash commands and skills for the composer menu. */
  listCommands(): Promise<SlashEntry[]>;
  settings(): SettingsPayload;
  saveSettings(input: SaveSettingsInput): Promise<AppInfo>;
  /** The API-key providers by name, keys included, for copying them to a server. */
  exportProviders(names: string[]): Record<string, ProviderConfig>;
  setAccessMode(mode: AccessMode): Promise<AppInfo>;
  setModel(input: ModelChoiceInput): Promise<AppInfo>;
  flushSessionIndex(): Promise<void>;
  listSessions(options?: SessionListOptions): Promise<SessionSummary[]>;
  searchSessions(
    query: string,
    options?: Omit<SessionListOptions, "query">,
  ): Promise<SessionSummary[]>;
  readSession(id: string): Promise<Event[]>;
  readMessageHistory(id: string): Promise<import("./message-branches").MessageHistory>;
  editMessage(
    id: string,
    messageId: string,
    text: string,
    reasoning?: ReasoningEffort,
    input?: import("./message-branches").MessageEditOptions,
  ): Promise<import("./message-branches").MessageHistory>;
  selectMessageBranch(
    id: string,
    messageId: string,
    variantId: string,
  ): Promise<import("./message-branches").MessageHistory>;
  renameSession(id: string, title: string): Promise<SessionSummary>;
  deleteSession(
    id: string,
    input?: { confirm?: boolean } | boolean,
  ): Promise<{ id: string; trash: string }>;
  forkSession(id: string, options?: ForkSessionOptions): Promise<SessionSummary>;
  inspectProvider(
    baseUrl: string,
  ): Promise<import("../../shared/provider-protection").ProviderGatewayInspection>;
  discover(input: {
    protocol?: DiscoverProtocol;
    baseUrl: string;
    apiKey?: string;
    headers?: Record<string, string>;
  }): Promise<DiscoverResult>;
  test(input: { model: string; providerId?: string; draftToken?: string }): Promise<{
    ok: boolean;
    message: string;
    latencyMs: number;
    errorKind?: string;
    status?: number;
  }>;
  modelMetadata(input: {
    model: string;
    providerId?: string;
    draftToken?: string;
    refresh?: boolean;
  }): Promise<ModelMetadata>;
  registerDraft(input: { provider: unknown; providerId?: string }): { draftToken: string };
  acceptTrust(): Promise<AppInfo>;
  rejectTrust(): Promise<AppInfo>;
  catalogList(): Promise<CatalogSummary[]>;
  catalogProvider(id: string): Promise<CatalogProvider | undefined>;
  catalogStatus(): Promise<CatalogStatus>;
  catalogSync(): Promise<CatalogStatus>;
  actualizeProvider(id: string): Promise<{
    providerId: string;
    modelMetadataBaseline: ProviderConfig["models"];
    info: AppInfo;
    models: number;
    added: string[];
    updated: string[];
    removed: string[];
    warnings: string[];
    probedModel: string;
    probe: ProbeResult;
  }>;
  probeModel(id: string, model: string): Promise<{ result: ProbeResult; info: AppInfo }>;
  testWebSearch(input: {
    providerId: WebSearchProviderId;
    query?: string;
    config?: unknown;
  }): Promise<WebSearchTestResult>;
  /** Checks an image service and lists the models it offers. Generates nothing. */
  imageModels(
    command: Record<string, unknown>,
  ): Promise<import("../../shared/image-generation").ImageModelsResult>;
  /**
   * Marks runs the previous process left mid-way as interrupted and resumes them once
   * (sessions.autoResume). Called after the UI subscribed, so it sees the resumed runs.
   */
  resumeInterrupted(): Promise<{ interrupted: string[]; resumed: string[] }>;
  dispose(): Promise<void>;
}
