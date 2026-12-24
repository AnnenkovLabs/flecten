import type { ModuleSurface } from "../../../shared/modules";
import { t } from "./i18n.svelte";
import type { IconName } from "./icons";
import type { SubagentView } from "./run/subagents.svelte";
import { subagentStatus } from "./subagent-presentation";
import type { DockSurfaceId, WorkspaceSurface } from "./workspace.svelte";

export interface DockSurfaceDescriptor {
  id: DockSurfaceId;
  label: string;
  icon: IconName;
  count?: number;
  avatar?: number;
  status?: string;
  state?: SubagentView["status"];
  /** The full path or folder when the label is a short name. */
  tooltip?: string;
  /** Holds edits that are not on disk. */
  unsaved?: boolean;
  /** The folder of a file whose name another tab has too. */
  detail?: string;
}

/** A tab of the focus layout, where the conversation is a tab as well. */
export type HeaderTab = Omit<DockSurfaceDescriptor, "id" | "icon"> & {
  id: WorkspaceSurface;
  icon?: IconName;
};

export function buildDockSurfaces(input: {
  changes: number;
  checkpoints: number;
  /** Offered with a pull request at hand; an open tab keeps its entry without one. */
  pull?: { number: number | undefined; open: boolean };
  subagents: readonly SubagentView[];
  /** Subagents of side chats: shown only while they hold a tab. */
  sideSubagents?: readonly SubagentView[];
  moduleSurfaces: readonly ModuleSurface[];
  /** What the chat's browser waits to show the person. */
  browser?: string | undefined;
}): DockSurfaceDescriptor[] {
  return [
    { id: "changes", label: t("Changes"), icon: "edit", count: input.changes },
    { id: "git", label: t("Git"), icon: "branch" },
    ...(input.pull?.number || input.pull?.open
      ? [
          {
            id: "pull" as const,
            label: input.pull.number ? `#${input.pull.number}` : t("Pull request"),
            icon: "pull" as const,
          },
        ]
      : []),
    { id: "history", label: t("History"), icon: "refresh", count: input.checkpoints },
    { id: "terminal", label: t("Terminal"), icon: "terminal" },
    {
      id: "browser",
      label: t("Browser"),
      icon: "browser",
      ...(input.browser ? { status: input.browser, state: "running" as const } : {}),
    },
    ...(input.subagents.length
      ? [{ id: "chats" as const, label: t("Chats"), icon: "chat" as const }]
      : []),
    ...[...input.subagents, ...(input.sideSubagents ?? [])].map((agent) => ({
      id: `subagent:${agent.id}` as const,
      label: agent.name,
      icon: "spark" as const,
      avatar: agent.avatar,
      status: subagentStatus(agent.status),
      state: agent.status,
    })),
    ...input.moduleSurfaces.map((entry) => ({
      id: `module:${entry.module}:${entry.id}` as const,
      label: entry.title,
      icon: "layers" as const,
    })),
  ];
}
