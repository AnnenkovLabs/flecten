<script lang="ts">
  import { useLines } from "../lib/lines/store.svelte";
  import type { ModuleSurface } from "../../../shared/modules";
  import { t } from "../lib/i18n.svelte";
  import type { Phase } from "../lib/run-machine";
  import type { SubagentView } from "../lib/run/subagents.svelte";
  import { subagentStatus } from "../lib/subagent-presentation";
  import type { WorkspaceSurface } from "../lib/workspace.svelte";
  import Icon from "./Icon.svelte";
  import MorphIcon from "./MorphIcon.svelte";
  import PanelTabs, { type PanelTab } from "./PanelTabs.svelte";
  import SessionState from "./SessionState.svelte";
  const lines=useLines();
  const owner=$derived(lines?.owner && lines.find(lines.owner));

  interface Props {
    title: string;
    branch: string;
    phase: Phase;
    busy: boolean;
    stopping: boolean;
    coolingDown: boolean;
    onStop: () => void;
    surface: WorkspaceSurface;
    changes: number;
    checkpoints: number;
    subagents?: SubagentView[];
    moduleSurfaces?: ModuleSurface[];
    splitMode: boolean;
    canSplit: boolean;
    dockOpen: boolean;
    onSelect: (surface: WorkspaceSurface) => void;
    onToggleDockOpen: () => void;
    onToggleSplit: () => void;
  }

  let {
    title,
    branch,
    phase,
    busy,
    stopping,
    coolingDown,
    onStop,
    surface,
    changes,
    checkpoints,
    subagents = [],
    moduleSurfaces = [],
    splitMode,
    canSplit,
    dockOpen,
    onSelect,
    onToggleDockOpen,
    onToggleSplit,
  }: Props = $props();

  const tabs = $derived<PanelTab[]>([
    { id: "thread", label: t("Conversation") },
    ...(subagents.length ? [{ id: "chats" as const, label: t("Chats") }] : []),
    { id: "changes", label: t("Changes"), count: changes },
    { id: "history", label: t("History"), count: checkpoints },
    { id: "terminal", label: t("Terminal") },
    ...subagents.map((agent) => ({
      id: `subagent:${agent.id}` as const,
      label: agent.name,
      avatar: agent.avatar,
      status: subagentStatus(agent.status),
      state: agent.status,
    })),
    ...moduleSurfaces.map((entry) => ({
      id: `module:${entry.module}:${entry.id}` as const,
      label: entry.title,
    })),
  ]);
</script>

<header class="main-head" data-harness-region="header" data-layout={splitMode ? "split" : "focus"}>
  <div class="title-line">
    <SessionState {phase} {busy} {stopping} {coolingDown} {onStop} />
    <h1 data-tooltip={title}>{title}{#if owner}<small> {t("Started by {0}",[owner.line.name])}</small>{/if}</h1>
    {#if branch}
      <span class="branch" data-tooltip={branch}>
        <Icon name="branch" size={12} />
        <span>{branch}</span>
      </span>
    {/if}
  </div>

  <div class="workspace-tools">
    {#if splitMode}
      {#if !dockOpen}
        <button
          class="dock-toggle"
          type="button"
          aria-pressed={false}
          aria-label={t("Show right panel")}
          data-right-panel-toggle
          data-tooltip={t("Show right panel")}
          onclick={onToggleDockOpen}
        >
          <MorphIcon name="panel-right-open" size={15} />
        </button>
      {/if}

      <button
        class="split-button"
        type="button"
        aria-pressed={true}
        aria-label={t("Switch to tabbed view")}
        data-tooltip={t("Switch to tabbed view")}
        onclick={onToggleSplit}
      >
        <span>{t("Tabs")}</span>
      </button>
    {:else}
      <PanelTabs {tabs} activeTab={surface} hidden={false} onSelectTab={onSelect} />
      {#if canSplit}
        <button
          class="split-button"
          type="button"
          aria-pressed={false}
          aria-label={t("Conversation and panel side by side")}
          data-tooltip={t("Show the conversation and selected panel side by side")}
          onclick={onToggleSplit}
        >
          <MorphIcon name="panel-right-open" size={15} />
          <span>{t("Side by side")}</span>
        </button>
      {/if}
    {/if}
  </div>
</header>

<style>
  h1 small {color:var(--muted); font-size:12px; font-weight:400}
  .main-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex: none;
    min-width: 0;
    min-height: max(44px, var(--control-h));
    padding-inline: 20px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
  }

  .title-line {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 160px;
    min-width: 0;
  }

  .title-line h1 {
    overflow: hidden;
    color: var(--text);
    font-size: 14px;
    font-weight: 550;
    letter-spacing: -0.01em;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .branch {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    max-width: 150px;
    padding: 2px 7px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--text) 4%, transparent);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.05);
    color: var(--muted);
    font-family: var(--mono);
    font-size: 11.5px;
    line-height: 1.35;
    white-space: nowrap;
  }

  .branch :global(.icon) {
    flex: none;
  }

  .branch span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .workspace-tools {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 0 1 auto;
    min-width: 0;
  }

  .dock-toggle {
    display: grid;
    place-items: center;
    width: max(28px, var(--control-sm-h));
    height: max(28px, var(--control-sm-h));
    flex: none;
    border-radius: 6px;
    color: var(--muted);
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .dock-toggle:hover {
    background: var(--raised);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.06);
    color: var(--text);
  }

  .split-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: max(28px, var(--control-sm-h));
    padding: 0 9px;
    flex: none;
    border-radius: 6px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .split-button:hover {
    background: var(--raised);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.06);
    color: var(--text);
  }

  @media (max-width: 900px) {
    .main-head {
      flex-wrap: wrap;
      gap: 4px 12px;
      padding: 8px 16px 6px;
    }

    .title-line {
      flex: 1 1 100%;
    }

    .workspace-tools {
      width: 100%;
      justify-content: space-between;
    }
  }
</style>
