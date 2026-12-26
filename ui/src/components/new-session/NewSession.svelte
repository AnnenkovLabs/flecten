<script lang="ts">
  import { phone } from "../../lib/phone.svelte";
  import { browser } from "../../lib/remote/state.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { Snippet } from "svelte";
  import {
    filterRecent,
    type NewSessionProject,
    type NewSessionTask,
    RECENT_STATUS,
  } from "../../lib/new-session";
  import type { Place } from "../../lib/place";
  import { themeState } from "../../lib/theme.svelte";
  import PrismHomeCanvas from "../themes/PrismHomeCanvas.svelte";
  import PrismStudioCard from "../themes/PrismStudioCard.svelte";
  import Icon from "../Icon.svelte";
  import ProjectPicker from "./ProjectPicker.svelte";
  import RecentTasks from "./RecentTasks.svelte";
  import WorkplacePicker from "./WorkplacePicker.svelte";
  import "./new-session.css";

  interface Props {
    project: NewSessionProject | null;
    recentProjects?: NewSessionProject[];
    tasks?: NewSessionTask[];
    busy?: boolean;
    composer: Snippet;
    /** The picked model as `provider/model`. */
    model: string;
    onSelectProject: (place: Place) => void | Promise<void>;
    onChooseFolder: () => void;
    onChooseProjectless: () => void;
    onSelectTask: (id: string) => void;
  }

  let {
    project,
    recentProjects = [],
    tasks = [],
    busy = false,
    composer,
    model,
    onSelectProject,
    onChooseFolder,
    onChooseProjectless,
    onSelectTask,
  }: Props = $props();

  /** Prism has its own card of chats, in Flexure the sidebar already lists them. */
  const listed = $derived(themeState.current !== "obsidian-prism" && themeState.current !== "flexure");
  let attentionOnly = $state(false);
  const attention = $derived(tasks.filter((task) => RECENT_STATUS[task.status].needsAttention));
  const recent = $derived(filterRecent(attentionOnly ? attention : tasks, "", 5));

  $effect(() => {
    if (attention.length === 0) attentionOnly = false;
  });
</script>

<section class="ns" aria-label={t("New task")} aria-busy={busy || undefined}>
  {#if themeState.current === "obsidian-prism" && themeState.prism.shaders}
    <PrismHomeCanvas />
  {/if}
  <div class="ns-frame">
    <div class="ns-project-context">
      <ProjectPicker
        current={project}
        recent={recentProjects}
        onSelect={({ path, location }) => path && void onSelectProject({ path, location })}
        {onChooseFolder}
        {onChooseProjectless}
      />
      {#if project}<WorkplacePicker {project} {model} onSwitch={onSelectProject} {onSelectTask} />{/if}
      {#if !project && !browser}
        <button class="ns-add-folder" type="button" onclick={onChooseFolder}>
          <Icon name="folder-plus" size={15} />{t("Add folder")}
        </button>
      {/if}
    </div>

    <section class="ns-launch" aria-labelledby="new-session-heading">
      <header class="ns-intro">
        <h1 class="ns-greeting" id="new-session-heading">{t("What needs to be done?")}</h1>
        {#if !project && !browser && themeState.current !== "flexure"}
          <p class="ns-project-empty">{t("Add a folder to work on a project. You can also start a task without one.")}</p>
        {/if}
      </header>

      {#if themeState.current === "obsidian-prism"}
        <PrismStudioCard {tasks} {onSelectTask} />
      {/if}

      {#if !phone.current}{@render composer()}{/if}
    </section>

    {#if listed && recent.length > 0}
      <section class="ns-recent" aria-labelledby="new-session-recent">
        <div class="ns-recent-head">
          <h2 id="new-session-recent">{t("Back to work")}</h2>
          {#if attention.length > 0}
            <button
              class="ns-attention-filter"
              class:is-active={attentionOnly}
              type="button"
              aria-pressed={attentionOnly}
              onclick={() => (attentionOnly = !attentionOnly)}
            > {t("Needs attention")} <span>{attention.length}</span>
            </button>
          {/if}
        </div>
        <RecentTasks tasks={recent} projectName={project?.name ?? ""} onSelect={onSelectTask} />
      </section>
    {:else if listed && project}
      <p class="ns-recent-empty">{t("Tasks for this project will appear here.")}</p>
    {/if}
  </div>
</section>
{#if phone.current}{@render composer()}{/if}
