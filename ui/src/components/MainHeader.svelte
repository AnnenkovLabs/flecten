<script lang="ts">
  import { useLines } from "../lib/lines/store.svelte";
  import { getContext } from "svelte";
  import { type GitStore, gitKey } from "../lib/git/store.svelte";
  import type { Computer } from "../../../shared/computers";
  import type { ModuleSurface } from "../../../shared/modules";
  import { shortLinks } from "../lib/link-tags/tag";
  import { t } from "../lib/i18n.svelte";
  import type { Phase } from "../lib/run-machine";
  import type { SubagentView } from "../lib/run/subagents.svelte";
  import { subagentStatus } from "../lib/subagent-presentation";
  import type { WorkspaceSurface } from "../lib/workspace.svelte";
  import ComputerChip from "./computers/ComputerChip.svelte";
  import GitBar from "./git/GitBar.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";
  import MorphIcon from "./MorphIcon.svelte";
  import PanelTabs, { type PanelTab } from "./PanelTabs.svelte";
  import SessionState from "./SessionState.svelte";
  const git = getContext<GitStore | undefined>(gitKey);
  const lines=useLines();
  const owner=$derived(lines?.owner && lines.find(lines.owner));

  interface Props {
    title: string;
    /** Set when the folder is on another computer. */
    computer?: Computer | undefined;
    phase: Phase;
    busy: boolean;
    stopping: boolean;
    coolingDown: boolean;
    onStop: () => void;
    surface: WorkspaceSurface;
    changes: number;
    checkpoints: number;
    subagents?: SubagentView[];
    /** Whether this chat has a browser, and what it waits to show. */
    browser?: { present: boolean; status?: string | undefined } | undefined;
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
    computer,
    phase,
    busy,
    stopping,
    coolingDown,
    onStop,
    surface,
    changes,
    checkpoints,
    subagents = [],
    browser,
    moduleSurfaces = [],
    splitMode,
    canSplit,
    dockOpen,
    onSelect,
    onToggleDockOpen,
    onToggleSplit,
  }: Props = $props();

  let more = $state<HTMLButtonElement>();
  let moreOpen = $state(false);

  function pick(run: () => void): void {
    moreOpen = false;
    run();
  }

  const tabs = $derived<PanelTab[]>([
    { id: "thread", label: t("Conversation") },
    ...(subagents.length ? [{ id: "chats" as const, label: t("Chats") }] : []),
    ...(browser?.present || surface === "browser" ? [{ id: "browser" as const, label: t("Browser"), ...(browser?.status ? { status: browser.status } : {}) }] : []),
    { id: "changes", label: t("Changes"), count: changes },
    ...(git?.pullNumber || surface === "pull" ? [{ id: "pull" as const, label: git?.pullNumber ? `#${git.pullNumber}` : t("Pull request") }] : []),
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
    <h1 data-tooltip={title}>{shortLinks(title)}{#if owner}<small> {t("Started by {0}",[owner.line.name])}</small>{/if}</h1>
    {#if computer}<ComputerChip {computer} />{/if}
    <GitBar />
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
      {#if canSplit || !browser?.present}
        <button
          class="dock-toggle"
          type="button"
          bind:this={more}
          aria-label={t("More")}
          aria-haspopup="menu"
          aria-expanded={moreOpen}
          data-tooltip={t("More")}
          onclick={() => (moreOpen = !moreOpen)}
        >
          <Icon name="more" size={16} />
        </button>
      {/if}
    {/if}
  </div>
</header>

{#if moreOpen && !splitMode}
  <FloatingMenu role="menu" anchor={more ?? null} label={t("More")} width={280} preferred="below" align="end" onClose={() => (moreOpen = false)}>
    <div class="sidebar-action-list">
      {#if !browser?.present}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => onSelect("browser"))}>
          <Icon name="browser" />{t("Open browser")}
        </button>
      {/if}
      {#if canSplit}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(onToggleSplit)}>
          <Icon name="panel-right" />{t("Conversation and panel side by side")}
        </button>
      {/if}
    </div>
  </FloatingMenu>
{/if}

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

  /* Room for 120px of title next to the Git button. */
  .title-line:has(:global(.git-split)) {
    min-width: min(280px, 55%);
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
    border-radius: calc(6px * var(--round));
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
    border-radius: calc(6px * var(--round));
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
