import type { Actor } from "../../../shared/actor";
import type { StartedBy } from "../../../shared/chats";
import type { Difficulty } from "../../../shared/difficulty";
import type { QuestionAnswer } from "../../../shared/question";
import type { AttachmentSnapshot } from "../attachment-reference";
import type { ContextReference } from "../context-reference";
import type { QueueItemMode } from "../queue/types";
import type { ReasoningEffort } from "./reasoning";

export type { ReasoningEffort } from "./reasoning";

export type Command =
  | {
      type: "run";
      prompt: string;
      reasoning?: ReasoningEffort;
      /** Share of the characters that came from voice input, 0 to 100. */
      voiceShare?: number;
      surface?: "vr";
      /** Absent keeps the mode already in force for the chat. */
      difficulty?: Difficulty;
      sessionId?: string;
      attachments?: string[];
      attachmentSnapshot?: AttachmentSnapshot;
      contexts?: ContextReference[];
      inlineImages?: import("../../../shared/inline-images").InlineImage[];
      /** Id the client picked for this send; the same id twice starts one run. */
      clientId?: string;
      /** The run continues an interrupted one. */
      resumed?: boolean;
      /** The run continues the active work silently without adding a user message to the thread. */
      continuation?: boolean;
      internal?: boolean;
      /** Sent from a chat beside the one in front: the run leaves the focus where it is. */
      background?: boolean;
      actor?: Actor;
      /** The chat that leads this one, when its agent wrote the message. */
      orchestrator?: string;
      /** Set on the first run of a chat another chat started. */
      startedBy?: StartedBy;
      /** A summary event may wake the model to converse, without any tools. */
      summaryWake?: true;
    }
  | { type: "stop"; mode?: "graceful" | "force"; target?: "worker" }
  | { type: "status" }
  | { type: "modules.invoke"; input: import("../modules/types").ModuleSurfaceInput }
  | {
      type: "queue.add";
      text: string;
      mode?: QueueItemMode;
      actor?: Actor;
      orchestrator?: string;
      /** Share of the characters that came from voice input, 0 to 100. */
      voiceShare?: number;
      surface?: "vr";
      attachments?: string[];
      attachmentSnapshot?: AttachmentSnapshot;
      contexts?: ContextReference[];
      inlineImages?: import("../../../shared/inline-images").InlineImage[];
      /** Id the client picked; adding the same id again returns the existing item. */
      id?: string;
    }
  | { type: "queue.edit"; id: string; text: string }
  | { type: "queue.remove"; id: string }
  | { type: "queue.send"; id: string }
  | {
      type: "approval.respond";
      id: string;
      decision: "allow_once" | "allow_session" | "allow_always" | "deny";
      feedback?: string;
    }
  | { type: "approval.allowAll"; ids: string[] }
  | { type: "approval.denyAll"; ids: string[] }
  | {
      type: "question.respond";
      id: string;
      answers: QuestionAnswer[];
      note?: string;
      actor?: Actor;
      orchestrator?: string;
    }
  | { type: "question.dismiss"; id: string; note?: string }
  | { type: "checkpoint.list" }
  | { type: "checkpoint.diff"; id: string }
  | {
      type: "checkpoint.restore";
      id: string;
      expectedSessionId?: string;
      target?: "before" | "after";
      /** Overwrite files edited after the checkpoint. */
      force?: boolean;
      /** Also restore flecten.config.json, .flecten/ and .env files; off unless the user asks. */
      includeProtected?: boolean;
      paths?: string[];
    }
  | { type: "tool.cancel"; callId: string }
  | { type: "plan.set"; active: boolean; approved?: string }
  | { type: "subagent.message"; message: import("../../../shared/subagents").ChatPost }
  | { type: "subagent.stop"; id: string }
  | { type: "jobs.list" }
  | { type: "jobs.stop"; id: string }
  /** Without `action` it compacts; `cancel` drops the pending one, `check` only asks. */
  | { type: "context.compact"; focus?: string; action?: "cancel" | "check" };

/** A command addressed to one session; without `sessionId` it goes to the focused session. */
export type RoutedCommand = Command & { sessionId?: string };
