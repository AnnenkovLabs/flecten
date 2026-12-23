<script lang="ts">
  import { HugeiconsIcon } from "@hugeicons/svelte";
  import { type EditorIcon, icons } from "../../../lib/atlas/editor-icons";
  import type { Template } from "../../../lib/atlas/editor-templates";
  import { t } from "../../../lib/i18n.svelte";
  import Icon from "../../Icon.svelte";

  export type Start = Template | "board" | "canvas" | "milestone";
  let { pick }: { pick: (start: Start, name: string) => void } = $props();
  const tiles: { id: Start; kind: string; name: () => string; line: () => string; glyph?: EditorIcon; icon?: "kanban" | "layers" | "star" }[] = [
    { id: "todo", kind: "page", glyph: "todo", name: () => t("To-do list"), line: () => t("Things to get done") },
    { id: "plan", kind: "page", glyph: "number", name: () => t("Plan"), line: () => t("Goal, steps and risks") },
    { id: "meeting", kind: "page", glyph: "page", name: () => t("Meeting notes"), line: () => t("Decisions and next actions") },
    { id: "board", kind: "board", icon: "kanban", name: () => t("Board"), line: () => t("Tasks in columns") },
    { id: "canvas", kind: "canvas", icon: "layers", name: () => t("Canvas"), line: () => t("Notes and arrows") },
    { id: "milestone", kind: "milestone", icon: "star", name: () => t("Milestone"), line: () => t("A goal with a date") },
  ];
</script>

<section aria-label={t("Start with")}>
  <h2>{t("Start with")}</h2>
  <div class="tiles">
    {#each tiles as tile (tile.id)}
      <!-- A title still being typed goes along, so the press must not blur it first. -->
      <button type="button" style:--kind={`var(--kind-${tile.kind})`} onmousedown={(e) => e.preventDefault()}
        onclick={() => pick(tile.id, tile.name())}>
        <span class="glyph" aria-hidden="true">
          {#if tile.glyph}<HugeiconsIcon icon={icons[tile.glyph]} size={18} strokeWidth={1.8} />
          {:else if tile.icon}<Icon name={tile.icon} size={18} stroke={1.8} />{/if}
        </span>
        <span class="words"><strong>{tile.name()}</strong><small>{tile.line()}</small></span>
      </button>
    {/each}
  </div>
</section>

<style>
  section { margin-top: 32px; }
  h2 { margin: 0 0 10px; font-size: 13px; font-weight: 600; color: var(--muted); }
  .tiles { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
  button {
    display: flex; align-items: flex-start; gap: 10px; min-width: 0; padding: 12px; border-radius: calc(10px * var(--round));
    background: var(--surface); box-shadow: inset 0 0 0 1px var(--line); text-align: start;
    transition: background-color 120ms;
  }
  button:hover { background: var(--raised); }
  button:active { transform: scale(0.98); }
  .glyph { display: grid; flex: none; place-items: center; width: 34px; height: 34px; border-radius: calc(9px * var(--round)); color: var(--kind); background: color-mix(in srgb, var(--kind) 15%, transparent); }
  .words { display: grid; gap: 2px; min-width: 0; overflow-wrap: anywhere; }
  strong { font-size: 13.5px; font-weight: 600; line-height: 1.35; color: var(--text); }
  small { font-size: 12px; line-height: 1.4; color: var(--muted); }
  @media (width < 720px) { .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); } button { flex-direction: column; } }
  @media (prefers-reduced-motion: reduce) { button { transition: none; } button:active { transform: none; } }
</style>
