<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import Heading from "../atlas/Heading.svelte";
  import Icon from "../Icon.svelte";

  /** The board's name, its filter (an icon until asked for) and its settings. */
  let { query = $bindable(), icon, title, autofocus, onIcon, onTitle, onSettings }: {
    query: string;
    icon: string;
    title: string;
    autofocus: boolean;
    onIcon: (icon: string) => void;
    onTitle: (title: string) => void;
    onSettings: () => void;
  } = $props();
  let filtering = $state(false);
  let input = $state<HTMLInputElement>();
  let toggle = $state<HTMLButtonElement>();

  export async function openSearch(): Promise<void> {
    filtering = true;
    await tick();
    input?.focus();
  }

  async function closeSearch(): Promise<void> {
    query = "";
    filtering = false;
    await tick();
    toggle?.focus();
  }
</script>

<header class="kb-head">
  <div class="kb-title">
    <Heading {icon} {title} kind="board" maxlength={80} {autofocus} {onIcon} {onTitle} />
  </div>

  <div class="kb-head-right">
    {#if filtering || query}
      <div class="kb-search">
        <Icon name="search" size={14} />
        <input
          bind:this={input}
          bind:value={query}
          onblur={() => { if (!query) filtering = false; }}
          onkeydown={(event) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            if (event.isComposing) return;
            event.preventDefault();
            void closeSearch();
          }}
          type="text"
          placeholder={t("Filter tasks")}
          aria-label={t("Filter tasks")}
        />
        {#if query}
          <button class="kb-icon-btn" type="button" aria-label={t("Clear search")}
            onclick={() => { query = ""; void openSearch(); }}>
            <Icon name="x" size={12} />
          </button>
        {/if}
      </div>
    {:else}
      <button bind:this={toggle} class="kb-icon-btn" type="button" aria-label={t("Filter tasks")}
        data-tooltip={t("Filter tasks")} onclick={openSearch}>
        <Icon name="search" size={16} />
      </button>
    {/if}

    <button class="kb-icon-btn" type="button" aria-haspopup="dialog" aria-label={t("Board settings")}
      data-tooltip={t("Board settings")} onclick={onSettings}>
      <Icon name="settings" size={16} />
    </button>
  </div>
</header>
