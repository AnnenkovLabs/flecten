import { AccessModeSchema } from "../../shared/access-mode";
import { configPath } from "../config/load";
import { isReasoningEffort } from "../core/types";
import { projectedMessages } from "../lines/delivery";
import { MOVE_COMMANDS, type MoveCommandType, moveHandlers } from "../move/handlers";
import { assertStays } from "../move/mark";
import { DiagnosticsRuntime } from "../observability/runtime";
import type { TelemetryRuntime } from "../observability/telemetry";
import { invalidateProviderAuthorization } from "../providers/registry";
import { isObject } from "../util/json";
import { ATLAS_COMMANDS, type AtlasCommandType, atlasHandlers } from "./atlas-handlers";
import { BROWSER_COMMANDS, type BrowserCommandType, browserHandlers } from "./browser-handlers";
import { CHATGPT_COMMANDS, type ChatGptCommandType, chatGptHandlers } from "./chatgpt-handlers";
import { LED_COMMANDS, type LedCommandType, ledHandlers } from "./chats/handlers";
import { DAEMON_COMMANDS } from "./daemon-commands";
import {
  DICTIONARY_COMMANDS,
  type DictionaryCommandType,
  dictionaryHandlers,
} from "./dictionary-handlers";
import {
  EXTENSION_COMMANDS,
  type ExtensionCommandType,
  extensionHandlers,
} from "./extension-handlers";
import { saveProjectFile } from "./file-edit";
import { previewFile } from "./file-preview";
import { GIT_COMMANDS, type GitCommandType, gitHandlers } from "./git-handlers";
import { historyPages } from "./history-pages";
import { taskOrigins } from "./line-origin";
import { LINES_COMMANDS, type LinesCommandType, linesHandlers } from "./lines-handlers";
import { MessageEditOptionsSchema, type MessageHistory } from "./message-branches";
import { MODULE_COMMANDS, type ModuleCommandType, moduleHandlers } from "./module-handlers";
import { projectList } from "./project-list";
import { parseProviderTestCommand } from "./provider-state";
import { PULL_COMMANDS, type PullCommandType, pullHandlers } from "./pull-handlers";
import { pullRequestContext } from "./pull-request-context";
import { REVIEW_COMMANDS, type ReviewCommandType, reviewHandlers } from "./review-handlers";
import { SANDBOX_COMMANDS, type SandboxCommandType, sandboxHandlers } from "./sandbox-handlers";
import { SCHEDULE_COMMANDS, type ScheduleCommandType, scheduleHandlers } from "./schedule/handlers";
import { SERVER_COMMANDS, type ServerCommandType, serverHandlers } from "./server-commands";
import { count, flag, headers, optionalId, page, required, strings, text } from "./server-input";
import {
  type Handler,
  type RunErrorReporter,
  SESSION_COMMANDS,
  sessionHandlers,
} from "./server-session-handlers";
import type { AppService } from "./service";
import { exportSession } from "./session-export";
import { inspectSqliteFile } from "./sqlite-viewer";
import { STORAGE_COMMANDS, type StorageCommandType } from "./storage-bootstrap";
import { TWIN_COMMANDS, type TwinCommandType, twinHandlers } from "./twin-handlers";
import { parseWebSearchTestCommand } from "./web-search-ops";
import { listWorkspaceFiles } from "./workspace";
import { changeWorkspaceFile } from "./workspace-files";
import { workspaceGit } from "./workspace-git";
import { replaceWorkspace } from "./workspace-replace";
import { searchWorkspace } from "./workspace-search";

export type { CommandInput } from "./server-input";
export { isSessionId } from "./server-input";
export type { Reply } from "./server-session-handlers";

const PROTOCOLS = ["openai-chat", "openai-responses", "anthropic-messages", "gemini"] as const;

const APP_COMMANDS = [
  "agent.ui.result",
  "access.set",
  "context.pull-request",
  "hooks.test",
  "diagnostics.export",
  "telemetry.rotate",
  "telemetry.send",
  "telemetry.track",
  "catalog.list",
  "catalog.provider",
  "catalog.status",
  "catalog.sync",
  "commands.list",
  "files.list",
  "files.read",
  "files.sqlite",
  "files.write",
  "files.change",
  "files.search",
  "files.replace",
  "files.git",
  "ide.terminal",
  "hello",
  "model.metadata",
  "model.probe",
  "model.set",
  "provider.actualize",
  "provider.inspect",
  "provider.discover",
  "provider.draft",
  "provider.test",
  "provider.reauthorize",
  "projects.list",
  "sessions.delete",
  "sessions.edit",
  "sessions.branch",
  "sessions.export",
  "sessions.fork",
  "sessions.get",
  "sessions.list",
  "sessions.rename",
  "sessions.search",
  "settings.get",
  "settings.save",
  "status",
  "trust.accept",
  "trust.reject",
  "voice.status",
  "voice.transcribe",
  "voice.cancel",
  "voice.check",
  "voice.prepare",
  "websearch.test",
  "images.models",
] as const;

const runtimeCommands = [
  ...APP_COMMANDS,
  ...CHATGPT_COMMANDS,
  ...LINES_COMMANDS,
  ...ATLAS_COMMANDS,
  ...BROWSER_COMMANDS,
  ...GIT_COMMANDS,
  ...PULL_COMMANDS,
  ...SESSION_COMMANDS,
  ...EXTENSION_COMMANDS,
  ...MODULE_COMMANDS,
  ...DICTIONARY_COMMANDS,
  ...TWIN_COMMANDS,
  ...REVIEW_COMMANDS,
  ...SANDBOX_COMMANDS,
  ...SERVER_COMMANDS,
  ...SCHEDULE_COMMANDS,
  ...STORAGE_COMMANDS,
  ...MOVE_COMMANDS,
  ...LED_COMMANDS,
] as const;
/** The shell protocol includes commands answered by the daemon before reaching the sidecar. */
export const COMMAND_TYPES = [...runtimeCommands, ...DAEMON_COMMANDS].sort();
export type CommandType =
  | (typeof APP_COMMANDS)[number]
  | (typeof SESSION_COMMANDS)[number]
  | ChatGptCommandType
  | LinesCommandType
  | AtlasCommandType
  | BrowserCommandType
  | GitCommandType
  | PullCommandType
  | ExtensionCommandType
  | ModuleCommandType
  | DictionaryCommandType
  | TwinCommandType
  | ReviewCommandType
  | SandboxCommandType
  | ServerCommandType
  | ScheduleCommandType
  | MoveCommandType
  | LedCommandType;
export type ProtocolCommandType = CommandType | StorageCommandType;

/** Commands that change what the status line shows; the server sends a fresh one after them. */
export const REFRESH_AFTER: ReadonlySet<string> = new Set([
  "hello",
  "status",
  "trust.accept",
  "trust.reject",
  "settings.save",
  "model.set",
  "access.set",
  "provider.actualize",
]);

export function isCommandType(type: string): type is ProtocolCommandType {
  return (runtimeCommands as readonly string[]).includes(type);
}

/**
 * Validates each command and calls the app. A handler returns the response payload, or
 * undefined when the command has no response (the run streams events instead).
 */
export function createHandlers(
  app: AppService,
  onRunError: RunErrorReporter,
  diagnostics?: DiagnosticsRuntime,
  telemetry?: TelemetryRuntime,
): Record<CommandType, Handler> {
  return {
    ...appHandlers(app, diagnostics, telemetry),
    ...atlasHandlers(app),
    ...browserHandlers(app),
    ...chatGptHandlers(app),
    ...gitHandlers(app),
    ...pullHandlers(app),
    ...linesHandlers(app),
    ...sessionHandlers(app, onRunError),
    ...extensionHandlers(app),
    ...moduleHandlers(app),
    ...dictionaryHandlers(app),
    ...twinHandlers(app),
    ...reviewHandlers(app),
    ...sandboxHandlers(app),
    ...serverHandlers(app),
    ...scheduleHandlers(app),
    ...moveHandlers(app),
    ...ledHandlers(app),
  };
}

function appHandlers(
  app: AppService,
  diagnostics?: DiagnosticsRuntime,
  telemetry?: TelemetryRuntime,
): Record<(typeof APP_COMMANDS)[number], Handler> {
  const readPage = historyPages<MessageHistory>();
  return {
    "agent.ui.result": (command) => {
      app.agentHost.answer(command.result);
      return {};
    },
    "projects.list": async () => ({ projects: await projectList(app) }),
    "hooks.test": async (command) => ({ hookTest: await app.testHook(command) }),
    "diagnostics.export": async () => ({
      diagnostics: await (diagnostics ?? new DiagnosticsRuntime(app.info().cwd)).bundle(
        app.settings().config,
        configPath(app.info().cwd),
      ),
    }),
    "telemetry.rotate": async () => {
      if (!telemetry) throw new Error("Telemetry is unavailable");
      return { telemetry: await telemetry.rotateId() };
    },
    "telemetry.send": async () => {
      if (telemetry) await telemetry.sendManual();
      else {
        await (diagnostics ?? new DiagnosticsRuntime(app.info().cwd)).telemetry(
          app.settings().config,
        );
      }
      return {};
    },
    "telemetry.track": (command) => {
      telemetry?.trackClient(command);
      return typeof command.requestId === "string" ? {} : undefined;
    },
    hello: () => undefined,
    "context.pull-request": async (command) => ({
      contextReference: await pullRequestContext(required(command, "url"), app.info().cwd),
    }),
    status: async (command) => {
      const sessionId = optionalId(command, "sessionId");
      if (!sessionId) return undefined;
      const state = await app.session.send({ type: "status", sessionId });
      return { state, info: app.info(sessionId) };
    },
    "trust.accept": async () => ({ info: await app.acceptTrust() }),
    "trust.reject": async () => ({ info: await app.rejectTrust() }),
    "sessions.list": async (command) => {
      const query = typeof command.query === "string" ? command.query : undefined;
      const options = { ...page(command), ...(query === undefined ? {} : { query }) };
      return { sessions: taskOrigins(app.info().cwd, await app.listSessions(options)) };
    },
    "sessions.search": async (command) => {
      if (typeof command.query !== "string") throw new Error("query is required");
      return { sessions: await app.searchSessions(command.query, page(command)) };
    },
    "sessions.get": async (command) => {
      const id = required(command, "id");
      if (flag(command, "versionsOnly")) {
        const { messageVersions } = await app.readMessageHistory(id);
        return { messageVersions };
      }
      return {
        ...(await readPage(command, id, async () => {
          const history = await app.readMessageHistory(id);
          if (app.lines)
            history.events = projectedMessages(app.lines.bySession(id), history.events);
          return history;
        })),
      };
    },
    "sessions.edit": async (command) => {
      if (app.lines) throw new Error("Send a new message to the line.");
      const reasoning = command.reasoning;
      if (reasoning !== undefined && !isReasoningEffort(reasoning))
        throw new Error("reasoning is invalid");
      await assertStays(app.info().cwd, required(command, "id"));
      const acknowledgeOnly = flag(command, "acknowledgeOnly");
      const history = await app.editMessage(
        required(command, "id"),
        required(command, "messageId"),
        text(command, "text"),
        reasoning,
        MessageEditOptionsSchema.parse(command),
      );
      return acknowledgeOnly ? {} : { ...history };
    },
    "sessions.branch": async (command) => {
      await assertStays(app.info().cwd, required(command, "id"));
      const acknowledgeOnly = flag(command, "acknowledgeOnly");
      const history = await app.selectMessageBranch(
        required(command, "id"),
        required(command, "messageId"),
        required(command, "variantId"),
      );
      return acknowledgeOnly ? {} : { ...history };
    },
    "sessions.export": async (command) => ({
      exported: await exportSession(app.info().cwd, required(command, "id")),
    }),
    "sessions.rename": async (command) => ({
      session: await app.renameSession(required(command, "id"), required(command, "title")),
    }),
    "sessions.delete": async (command) => {
      if (app.lines) throw new Error("Delete the line from Lines settings.");
      const id = required(command, "id");
      if (command.confirm !== true) throw new Error("confirm: true is required");
      await assertStays(app.info().cwd, id, ["leaving"]);
      const deleted = await app.deleteSession(id, { confirm: true });
      await app.schedules?.forget(id);
      return { ...deleted };
    },
    "sessions.fork": async (command) => {
      if (app.lines) throw new Error("Create a new line in Lines settings.");
      const id = required(command, "id");
      const sequence = count(command.sequence, "sequence");
      const turn = count(command.turn, "turn");
      if (turn === 0) throw new Error("turn must be a positive integer");
      const message = count(command.message, "message");
      const options = {
        ...(sequence === undefined ? {} : { sequence }),
        ...(turn === undefined ? {} : { turn }),
        ...(message === undefined ? {} : { message }),
      };
      return { session: await app.forkSession(id, options) };
    },
    "settings.get": () => {
      const payload = app.settings();
      return {
        settings: telemetry
          ? { ...payload, info: { ...payload.info, telemetry: telemetry.status() } }
          : payload,
      };
    },
    "access.set": async (command) => ({
      info: await app.setAccessMode(AccessModeSchema.parse(command.mode)),
    }),
    "settings.save": async (command) => {
      if (!isObject(command.config)) throw new Error("config is required");
      const clearApiKeys = strings(command.clearApiKeys);
      return {
        info: await app.saveSettings({
          config: command.config,
          baseline: command.baseline,
          clearApiKeys,
        }),
      };
    },
    "catalog.status": async () => ({ status: await app.catalogStatus() }),
    "catalog.sync": async () => ({ status: await app.catalogSync() }),
    "catalog.list": async () => ({ providers: await app.catalogList() }),
    "catalog.provider": async (command) => ({
      provider: await app.catalogProvider(required(command, "id")),
    }),
    "model.probe": async (command) => {
      const message = "provider and model are required";
      const result = await app.probeModel(
        required(command, "provider", message),
        required(command, "model", message),
      );
      return { ...result };
    },
    "provider.actualize": async (command) => {
      const result = await app.actualizeProvider(required(command, "id"));
      return { result, info: result.info };
    },
    "provider.inspect": async (command) => ({
      result: await app.inspectProvider(required(command, "baseUrl").trim()),
    }),
    "provider.discover": async (command) => {
      const rawProtocol = command.protocol;
      const protocol =
        rawProtocol === undefined || rawProtocol === "auto"
          ? "auto"
          : PROTOCOLS.find((item) => item === rawProtocol);
      if (!protocol) throw new Error(`protocol must be auto or ${PROTOCOLS.join(", ")}`);
      const apiKey = typeof command.apiKey === "string" ? command.apiKey : "";
      const extra = headers(command.headers);
      const result = await app.discover({
        protocol,
        baseUrl: required(command, "baseUrl").trim(),
        ...(apiKey.length > 0 ? { apiKey } : {}),
        ...(extra ? { headers: extra } : {}),
      });
      return { result };
    },
    "provider.draft": (command) => {
      if (!isObject(command.provider)) throw new Error("provider is required");
      const providerId = typeof command.providerId === "string" ? command.providerId : undefined;
      const result = app.registerDraft({
        provider: command.provider,
        ...(providerId ? { providerId } : {}),
      });
      return { result };
    },
    "provider.test": async (command) => ({
      result: await app.test(parseProviderTestCommand(command)),
    }),
    "model.metadata": async (command) => {
      const { refresh, ...target } = command;
      if (refresh !== undefined && typeof refresh !== "boolean") {
        throw new Error("refresh must be a boolean");
      }
      return {
        result: await app.modelMetadata({
          ...parseProviderTestCommand(target),
          ...(refresh === undefined ? {} : { refresh }),
        }),
      };
    },
    "provider.reauthorize": async (command) => {
      const providerId = required(command, "id");
      const model = required(command, "model");
      if (!app.settings().config.providers[providerId]?.models[model])
        throw new Error("Unknown provider or model");
      invalidateProviderAuthorization(providerId);
      return { result: await app.test({ providerId, model }) };
    },
    "model.set": async (command) => {
      const message = "provider and model are required";
      const reasoning = command.reasoning;
      if (reasoning !== undefined && !isReasoningEffort(reasoning)) {
        throw new Error("reasoning is invalid");
      }
      const variant = command.variant;
      if (variant !== undefined && typeof variant !== "string")
        throw new Error("variant is invalid");
      const sessionId = optionalId(command, "sessionId");
      const info = await app.setModel({
        ...(sessionId ? { sessionId } : {}),
        provider: required(command, "provider", message),
        model: required(command, "model", message),
        ...(reasoning ? { reasoning } : {}),
        ...(variant ? { variant } : {}),
      });
      return { info };
    },
    "files.list": async () => ({ ...(await listWorkspaceFiles(app.info().cwd)) }),
    "files.change": async (command) => {
      await changeWorkspaceFile(app.info().cwd, command);
      return {};
    },
    "files.search": async (command) => ({ search: await searchWorkspace(app.info().cwd, command) }),
    "files.replace": async (command) => ({
      replacement: await replaceWorkspace(app.info().cwd, command),
    }),
    "files.git": async (command) => ({ git: await workspaceGit(app.info().cwd, command) }),
    "ide.terminal": async (command) => {
      const terminal = await app.ideTerminal.command(command);
      return command.noReply === true ? undefined : { terminal };
    },
    "files.read": async (command) => ({
      file: await previewFile(app.info().cwd, required(command, "path", "path is required")),
    }),
    "files.sqlite": async (command) => ({
      sqlite: await inspectSqliteFile(app.info().cwd, command),
    }),
    "files.write": async (command) => ({ file: await saveProjectFile(app.info().cwd, command) }),
    "commands.list": async () => ({ commands: await app.listCommands() }),
    "voice.status": async () => ({ voice: await app.voice.status() }),
    "voice.check": async (command) => ({ voiceSetup: await app.voice.setup(command, false) }),
    "voice.prepare": async (command) => ({ voiceSetup: await app.voice.setup(command, true) }),
    "voice.transcribe": async (command) => ({ text: await app.voice.transcribe(command) }),
    "voice.cancel": (command) => {
      app.voice.cancel(required(command, "id"));
      return {};
    },
    "images.models": async (command) => ({ result: await app.imageModels(command) }),
    "websearch.test": async (command) => ({
      result: await app.testWebSearch(parseWebSearchTestCommand(command)),
    }),
  };
}
