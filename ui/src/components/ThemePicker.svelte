<script lang="ts">
  import { THEME_IDS, type ThemeId } from "../../../shared/theme";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";
  import "./theme-picker.css";

  interface Props {
    value: ThemeId;
    onchange: (theme: ThemeId) => void;
    surface?: "settings" | "onboarding";
  }

  let { value, onchange, surface = "settings" }: Props = $props();

  const items = $derived<
    Array<{
      id: ThemeId;
      name: string;
      subtitle: string;
      description: string;
      traits: string[];
    }>
  >([
    {
      id: "default",
      name: t("Default"),
      subtitle: "Flecten",
      description: t("Quiet graphite chrome, editorial Manrope typography, and balanced spacing with iris focus cues."),
      traits: [t("Balanced"), "Manrope", t("Graphite")],
    },
    {
      id: "minimalism",
      name: t("Minimalism"),
      subtitle: "Cursor · Grok Build",
      description: t("Dense matte workspace, compact chrome, sharp hairlines, and left-aligned framed prompt blocks."),
      traits: [t("Compact"), t("System sans"), t("Neutral")],
    },
    {
      id: "obsidian-prism",
      name: "Obsidian Prism",
      subtitle: t("Optical dark"),
      description: t("Smoked obsidian surfaces, pixel companions, liquid context vial, starfield effort slider, and calm optical shaders."),
      traits: [t("Airy"), t("Smoked glass"), t("Cobalt")],
    },
  ]);

  function onKeydown(event: KeyboardEvent, index: number): void {
    let next = -1;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      next = (index + 1) % THEME_IDS.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      next = (index - 1 + THEME_IDS.length) % THEME_IDS.length;
    } else if (event.key === "Home") {
      next = 0;
    } else if (event.key === "End") {
      next = THEME_IDS.length - 1;
    }
    if (next < 0) return;
    event.preventDefault();
    const id = THEME_IDS[next];
    if (!id) return;
    onchange(id);
    const parent = (event.currentTarget as HTMLElement).parentElement;
    parent?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[next]?.focus();
  }
</script>

<div
  class="theme-grid"
  class:is-onboarding={surface === "onboarding"}
  role="radiogroup"
  aria-label={t("Choose a theme")}
>
  {#each items as item, index (item.id)}
    {@const active = value === item.id}
    <button
      class="theme-card"
      class:is-active={active}
      data-theme-option={item.id}
      type="button"
      role="radio"
      aria-checked={active}
      tabindex={active ? 0 : -1}
      onclick={() => onchange(item.id)}
      onkeydown={(event) => onKeydown(event, index)}
    >
      <div class="preview" data-preview={item.id} aria-hidden="true">
        <div class="pv-titlebar">
          <span class="pv-brand"></span>
          <span class="pv-mode"></span>
          <span class="pv-dots"><i></i><i></i></span>
        </div>
        <div class="pv-body">
          <div class="pv-sidebar">
            <span class="pv-nav is-on"></span>
            <span class="pv-nav"></span>
            <span class="pv-nav is-short"></span>
          </div>
          <div class="pv-main">
            <div class="pv-prompt">
              <span></span>
              <span class="is-short"></span>
            </div>
            <div class="pv-trace">
              <i></i>
              <span></span>
            </div>
            <div class="pv-reply">
              <span></span>
              <span class="is-mid"></span>
            </div>
            <div class="pv-composer">
              <span class="pv-input"></span>
              <span class="pv-send"></span>
            </div>
          </div>
        </div>
      </div>

      <div class="card-copy">
        <div class="card-head">
          <div class="card-titles">
            <strong class="card-name">{item.name}</strong>
            <span class="card-sub">{item.subtitle}</span>
          </div>
          <span class="card-check" class:is-active={active} aria-hidden="true">
            {#if active}<Icon name="check" size={12} stroke={2.4} />{/if}
          </span>
        </div>
        <p class="card-desc">{item.description}</p>
        <div class="card-traits">
          {#each item.traits as trait (trait)}
            <span class="trait">{trait}</span>
          {/each}
        </div>
      </div>
    </button>
  {/each}
</div>
