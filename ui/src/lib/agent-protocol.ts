import type { DictionaryEntry, DictionarySnapshot } from "../../../shared/dictionary";
import type { Difficulty } from "../../../shared/difficulty";
import type { SessionState } from "../../../shared/session-state";
import type { SubagentEnvelope } from "../../../shared/subagents";
import type { TwinSnapshot } from "../../../shared/twin";
import type { AccountingEvent } from "./accounting-protocol";
import type { AgentCheckpointRestore, AgentMemoryContext, AgentNotice } from "./agent-types";
import type { ContextReference } from "./composer/context-types";
import type { ContextUsage } from "./context-usage";
import type { McpCommand, McpResponse } from "./mcp/protocol";
import type { EventAttachmentRef } from "./message-images";
import type { MessageActor } from "./message-types";
import type { ModuleCommand, ModuleResponse } from "./modules/protocol";
import type { PlanCommand, RunCommand } from "./run-command";
import type { LimitKind } from "./run-errors";
import type { ModelMetadataResult, ProviderCommand } from "./settings/provider-protocol";
import type {
  AgentBudget,
  AgentCheckpoint,
  AgentFilePreview,
  AgentInfo,
  AgentJob,
  AgentPendingApproval,
  AgentPromptStamp,
  AgentRestoreResult,
  AgentRunResult,
  AgentSessionSummary,
  AgentToolCall,
  AgentToolResult,
  AgentUsage,
  CatalogProviderInfo,
  CatalogStatus,
  CatalogSummary,
  DiscoverResult,
  HarnessSettings,
  ProbeResult,
  ProviderActualizeResult,
  ProviderTestResult,
  ReasoningEffort,
} from "./types";

export type { ContextSource, ContextUsage } from "./context-usage";
export type AgentEvent = AgentEventBody & {
  seq?: number;
  timestamp?: number;
  reasoningStartedAt?: number;
};
type AgentEventBody =
  | AgentLeafEvent
  | SubagentEnvelope<AgentChildEvent>
  | { type: "worker.event"; sessionId: string; event: WorkerSessionEvent };
type AgentChildEvent = Extract<AgentLeafEvent, { sessionId?: string }>;
type AgentLeafEvent =
  | import("zod").infer<typeof import("../../../shared/chatgpt").ChatGptChangedSchema>
  | import("./lines/api").LinesChanged
  | import("./server/api").ServerChanged
  | import("./computers/api").ComputersEvent
  | import("./flamewake/api").FlamewakeEvent
  | import("./git/api").GitEvent
  | import("zod").infer<typeof import("../../../shared/atlas").AtlasChangedSchema>
  | {
      type: "subagent.update";
      sessionId: string;
      update: import("../../../shared/subagents").SubagentUpdate;
    }
  | import("../../../shared/task-progress").TaskProgressEvent
  | import("./run/diagnostic-events").DiagnosticEvent
  | import("../../../shared/storage-migration").StorageMigrationEvent
  | import("../../../shared/model-choice").ModelSelected
  | import("../../../shared/message-branches").HistoryEdited
  | import("../../../shared/message-branches").HistorySelected
  | import("../../../shared/twin-activity").TwinActivityEvent
  | (import("../../../shared/question").QuestionEvent | import("../../../shared/plan").PlanEvent)
  | {
      type: "worker.acceptance";
      sessionId: string;
      acceptance: import("../../../shared/worker-assignment").WorkerAcceptance;
    }
  | { type: "session.state"; sessionId: string; state: SessionState }
  | {
      type: "session.started";
      origin?: import("../../../shared/lines").LinesMessageOrigin;
      messageId?: string;
      sessionId: string;
      provider: string;
      model: string;
      prompt?: string;
      attachments?: EventAttachmentRef[];
      attachmentSnapshot?: { media?: EventAttachmentRef[] };
      role?: "talker" | "worker";
      reasoning?: ReasoningEffort;
      difficulty?: Difficulty;
      system?: AgentPromptStamp;
      queueId?: string;
      resumed?: boolean;
      continuation?: boolean;
      internal?: boolean;
      actor?: MessageActor;
      /** With `actor: "agent"`: the chat that wrote the message. */
      orchestrator?: string;
      startedBy?: import("../../../shared/chats").StartedBy;
      budget?: AgentBudget;
    }
  | AgentMemoryContext
  | AgentNotice
  | { type: "job.started"; sessionId: string; job: AgentJob }
  | {
      type: "job.finished";
      sessionId: string;
      job: AgentJob;
      notify: boolean;
      /** Set when the job's file changes were saved as a checkpoint. */
      checkpoint?: unknown;
    }
  | AccountingEvent
  | { type: "run.interrupted"; sessionId: string; at: number; reason: string }
  | { type: "approval.requested"; sessionId: string; approval: AgentPendingApproval }
  | {
      type: "approval.resolved";
      sessionId: string;
      id: string;
      choice: "allow_once" | "allow_session" | "allow_always" | "deny";
      by: "user" | "timeout" | "aborted" | "policy" | "persistence";
    }
  | { type: "sessions.interrupted"; interrupted: string[]; resumed: string[] }
  | { type: "turn.started"; sessionId: string; turn: number }
  | { type: "input.translated"; sessionId: string; input: string; language: string }
  | { type: "translation.failed"; sessionId: string; message: string }
  | { type: "message.started"; sessionId: string }
  | { type: "message.delta"; sessionId: string; text: string }
  | { type: "reasoning.delta"; sessionId: string; text: string }
  | { type: "clock.applied"; sessionId: string; text: string }
  | {
      type: "message.finished";
      private?: boolean;
      sessionId: string;
      text: string;
      reasoning: string;
      toolCalls: AgentToolCall[];
      summary?: string;
      complete?: boolean;
      display?: { text: string; reasoning: string; summary?: string };
    }
  | { type: "message.reset"; sessionId: string; reason: string }
  | { type: "model.fallback"; sessionId: string; provider: string; model: string; reason: string }
  | {
      type: "provider.retry";
      sessionId: string;
      kind: string;
      attempt: number;
      delayMs: number;
      until: number;
      reason: string;
    }
  | {
      type: "tool_call.progress";
      sessionId: string;
      index: number;
      name?: string;
      delta?: string;
    }
  | import("../../../shared/image-generation").ToolOutputEvent
  | { type: "tool.started"; sessionId: string; call: AgentToolCall }
  | { type: "tool.explained"; sessionId: string; callId: string; explanation: string }
  | { type: "session.titled"; sessionId: string; title: string; source: "auto" | "user" }
  | import("../../../shared/agent-ui").AgentUiEvent
  | { type: "tool.finished"; sessionId: string; call: AgentToolCall; result: AgentToolResult }
  | {
      type: "steer.applied";
      origin?: import("../../../shared/lines").LinesMessageOrigin;
      messageId?: string;
      sessionId: string;
      text: string;
      actor?: MessageActor;
      orchestrator?: string;
      attachments?: EventAttachmentRef[];
      attachmentSnapshot?: { media?: EventAttachmentRef[] };
      queueId?: string;
    }
  | import("../../../shared/compaction").CompactionNotice
  | (import("../../../shared/compaction").CompactionEnd & {
      summary: string;
      displaySummary?: string;
      pruned: number;
      before?: number;
      after?: number;
      kept?: number;
      page?: number;
      path?: string;
      source?: "model" | "deterministic";
      focus?: string;
    })
  | {
      type: "context.rewound";
      sessionId: string;
      summary: string;
      next: string;
      focus?: string;
    }
  | {
      type: "usage";
      sessionId: string;
      usage: AgentUsage;
      provider?: string;
      model?: string;
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "vr_scene" | "progress";
    }
  | ({ type: "context.usage"; sessionId: string } & ContextUsage)
  | { type: "hook.finished"; sessionId: string; hook: import("../../../shared/hooks").HookRun }
  | { type: "turn.finished"; sessionId: string; turn: number; reason: string }
  | { type: "session.finished"; sessionId: string; result: AgentRunResult }
  | {
      type: "error";
      sessionId?: string;
      clientId?: string;
      code: string;
      message: string;
      reason?: string;
      status?: number;
      providerCode?: string;
      limit?: LimitKind;
      resetAt?: number;
    }
  | (ModuleResponse &
      McpResponse &
      import("./pane-protocol").PaneAnswer & {
        type: "response";
        directories?: string[];
        limited?: boolean;
        dictionary?: DictionarySnapshot;
        twin?: TwinSnapshot;
        review?: import("../../../shared/review").ReviewReply;
        search?: unknown;
        replacement?: unknown;
        drafts?: unknown;
        git?: unknown;
        requestId: string;
        ok: boolean;
        migration?: import("../../../shared/storage-migration").StorageMigrationState | null;
        error?: string;
        text?: string;
        diagnostics?: { path: string; report: unknown };
        telemetry?: import("../../../shared/telemetry").TelemetryStatus;
        exported?: { path: string };
        hookTest?: import("../../../shared/hooks").HookTestResult;
        skills?: import("./settings/extension-types").SkillMetadata[];
        skillCards?: unknown;
        resource?: { name: string; path: string; text: string; truncated: boolean };
        contextReference?: ContextReference;
        attachedContext?: import("./settings/extension-types").ExtensionContext;
        voice?: import("./voice-settings").VoiceDestination & { provider: string };
        voiceSetup?: import("./voice-settings").VoiceSetup;
        speechSetup?: { ready: boolean; message: string };
        settings?: {
          config: HarnessSettings;
          info: AgentInfo;
          subagentRoles?: { id: string; name: string; description: string }[];
          subagentRoleIssues?: { source: string; message: string }[];
          terminalProfiles?: import("../../../shared/terminal").TerminalProfile[];
        };
        providers?: CatalogSummary[];
        provider?: CatalogProviderInfo;
        status?: CatalogStatus;
        chatgpt?: import("../../../shared/chatgpt").ChatGptState;
        result?:
          | import("../../../shared/provider-protection").ProviderGatewayInspection
          | DiscoverResult
          | ProviderTestResult
          | ProbeResult
          | ProviderActualizeResult
          | { draftToken: string }
          | ModelMetadataResult
          | import("../../../shared/web-search").WebSearchTestResult
          | import("../../../shared/image-generation").ImageModelsResult;
        files?: string[];
        file?: AgentFilePreview;
        sqlite?: import("../../../shared/file-preview").SqliteResult;
        commands?: import("./agent-types").CustomCommandInfo[];
        context?: ContextUsage;
        /** context.compact: applied now (idle) or scheduled before the next request (busy). */
        compacted?: boolean;
        scheduled?: boolean;
        checkpoints?: AgentCheckpoint[];
        info?: AgentInfo;
        sessions?: AgentSessionSummary[];
        projects?: import("./run/projects.svelte").ProjectSessions[];
        session?: AgentSessionSummary;
        events?: AgentEvent[];
        nextPage?: string;
        messageVersions?: import("../../../shared/message-branches").MessageVersion[];
        replay?: import("./run/attach").AgentReplay;
        restore?: AgentRestoreResult;
        jobs?: AgentJob[];
        job?: AgentJob | null;
        state?: AgentInfo;
        approval?: { id: string; choice: "allow_once" | "allow_session" | "allow_always" | "deny" };
      })
  | ({ type: "status" } & AgentInfo)
  | import("./pane-protocol").PaneEvent
  | import("./run/reconnect").AgentExit
  | { type: "project.changed"; cwd: string; location?: string | null }
  | import("./run/projects.svelte").ProjectsChanged
  | { type: "session.open"; id: string }
  /** The shell kept the window in its folder: files are unsaved. */
  | { type: "project.blocked" }
  | { type: "line.open"; lineId: string; repo: string; number: number; comment: number }
  | { type: "mcp.link"; text: string };

export type AgentCommand =
  | { type: "agent.ui.result"; result: import("../../../shared/agent-ui").AgentUiResult }
  | (import("./lines/api").LinesCommand & { requestId: string })
  | (import("./atlas/api").AtlasCommand & { requestId: string })
  | (import("./server/api").ServerCommand & { requestId: string })
  | (import("./computers/api").ComputersCommand & { requestId: string })
  | (import("./flamewake/api").FlamewakeCommand & { requestId: string })
  | (import("../../../shared/storage-migration").StorageMigrationCommand & { requestId: string })
  | import("./pane-protocol").PaneCommand
  | ModuleCommand
  | ProviderCommand
  | import("../../../shared/twin-protocol").TwinCommand
  | import("../../../shared/review-protocol").ReviewCommand
  | import("../../../shared/question").QuestionCommand
  | import("../../../shared/summary-interaction").SummaryInteractionCommand
  | { type: "dictionary.list" | "dictionary.sync"; requestId: string }
  | {
      type: "dictionary.save";
      requestId: string;
      entry: DictionaryEntry;
      expectedRevision?: number;
    }
  | { type: "dictionary.forget"; requestId: string; id: string; expectedRevision: number }
  | { type: "diagnostics.export" | "telemetry.rotate" | "telemetry.send"; requestId: string }
  | import("../../../shared/telemetry").TelemetryTrackCommand
  | {
      type: "hooks.test";
      requestId: string;
      event: keyof import("./types").HooksSettings;
      index?: number;
      toolName?: string;
      hook?: import("./types").HookCommandSettings;
      sample?: import("../../../shared/hooks").HookSample;
    }
  | {
      type: "mcp.status" | "skills.list" | "skills.reload" | "skills.cards" | "skills.cards.cancel";
      requestId: string;
    }
  | {
      type: "skills.cards.write";
      model: import("../../../shared/model-choice").ModelChoice;
      all?: boolean;
      requestId: string;
    }
  | { type: "skills.resource"; name: string; path: string; requestId: string }
  | {
      type: "mcp.elicitation.respond";
      requestId: string;
      id: string;
      response: {
        action: "accept" | "decline" | "cancel";
        content?: Record<string, import("./settings/extension-types").ElicitationValue>;
      };
    }
  | McpCommand
  | { type: "voice.status"; requestId: string }
  | {
      type: "voice.transcribe";
      requestId: string;
      id: string;
      audio: string;
      mimeType: string;
      /** Another recording follows soon; the final one carries the whole speech. */
      live?: boolean;
      destination?: import("./voice-settings").VoiceDestination;
    }
  | { type: "voice.cancel"; requestId: string; id: string }
  | { type: "voice.check"; requestId: string; id: string; language: string }
  | { type: "voice.prepare"; requestId: string; id: string; language: string; model?: string }
  | { type: "voice.speech.prepare"; requestId: string; id: string }
  | RunCommand
  | ((RunCommand | PlanCommand) & { requestId: string })
  | {
      type: "stop";
      requestId: string;
      sessionId?: string;
      mode?: "graceful" | "force";
      target?: "worker";
    }
  | { type: "status" }
  | { type: "status"; requestId: string; sessionId: string }
  | {
      type: "steer" | "queue.add";
      origin?: import("../../../shared/lines").LinesMessageOrigin;
      requestId: string;
      sessionId?: string;
      id?: string;
      text: string;
      /** Share of the characters that came from voice input, 0 to 100. */
      voiceShare?: number;
      attachments?: string[];
      contexts?: ContextReference[];
      inlineImages?: import("../../../shared/inline-images").InlineImage[];
    }
  | { type: "queue.edit"; requestId: string; sessionId?: string; id: string; text: string }
  | { type: "queue.hold"; requestId: string; sessionId?: string; id: string; held: boolean }
  | { type: "queue.remove"; requestId: string; sessionId?: string; id: string }
  | { type: "queue.send"; requestId: string; sessionId?: string; id: string }
  | {
      type: "approval.respond";
      requestId: string;
      sessionId?: string;
      id: string;
      decision: "allow_once" | "allow_session" | "allow_always" | "deny";
      feedback?: string;
    }
  | { type: "approval.allowAll"; requestId: string; sessionId?: string; ids: string[] }
  | { type: "approval.denyAll"; requestId: string; sessionId?: string; ids: string[] }
  | { type: "tool.cancel"; requestId: string; sessionId?: string; callId: string }
  | {
      type: "subagent.message";
      requestId: string;
      sessionId?: string;
      message: import("../../../shared/subagents").ChatPost;
    }
  | { type: "subagent.stop"; requestId: string; sessionId?: string; id: string }
  | { type: "jobs.list"; requestId: string; sessionId?: string }
  | { type: "jobs.stop"; requestId: string; sessionId?: string; id: string }
  | {
      type: "files.change";
      requestId: string;
      operation: "create";
      path: string;
      directory: boolean;
    }
  | {
      type: "files.change";
      requestId: string;
      operation: "rename";
      path: string;
      destination: string;
    }
  | { type: "files.change"; requestId: string; operation: "trash"; path: string; confirm: true }
  | {
      type: "files.search";
      requestId: string;
      query: string;
      caseSensitive: boolean;
      wholeWord: boolean;
      include: string;
    }
  | import("./git/api").GitCommand
  | import("./schedules.svelte").ScheduleCommand
  | {
      type: "files.replace";
      requestId: string;
      action: "preview" | "apply";
      query: string;
      caseSensitive: boolean;
      wholeWord: boolean;
      include: string;
      replacement: string;
      files?: Array<{ path: string; expectedHash: string; count: number }>;
    }
  | { type: "files.list"; requestId: string }
  | { type: "files.draft"; requestId: string; path: string; text?: string; hash?: string }
  | { type: "files.drafts"; requestId: string }
  | { type: "files.read"; requestId: string; path: string }
  | import("../../../shared/file-preview").FilesSqliteCommand
  | { type: "files.write"; requestId: string; path: string; text: string; expectedHash: string }
  | { type: "commands.list"; requestId: string }
  | { type: "context.pull-request"; requestId: string; url: string }
  | import("../../../shared/compaction").CompactCommand
  | { type: "checkpoint.list"; requestId: string; sessionId?: string }
  | { type: "checkpoint.diff"; requestId: string; id: string }
  | AgentCheckpointRestore
  | { type: "hello" }
  | { type: "sessions.list"; requestId: string; query?: string; limit?: number; offset?: number }
  | { type: "sessions.search"; requestId: string; query: string; limit?: number; offset?: number }
  | import("./run/history-requests").HistoryCommand
  | { type: "sessions.rename"; requestId: string; id: string; title: string }
  | { type: "sessions.delete"; requestId: string; id: string; confirm: true }
  | { type: "sessions.export"; requestId: string; id: string }
  | { type: "sessions.fork"; requestId: string; id: string; sequence?: number; turn?: number }
  | { type: "settings.get"; requestId: string }
  | { type: "projects.list"; requestId: string }
  | { type: "trust.accept" | "trust.reject"; requestId: string }
  | {
      type: "access.set";
      requestId: string;
      mode: import("../../../shared/access-mode").AccessMode;
    }
  | {
      type: "settings.save";
      requestId: string;
      config: HarnessSettings;
      baseline?: HarnessSettings;
      clearApiKeys?: string[];
    };
export type WorkerSessionEvent = AgentChildEvent | SubagentEnvelope<AgentChildEvent>;
