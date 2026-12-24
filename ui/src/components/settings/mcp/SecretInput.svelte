<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";
  import { t } from "../../../lib/i18n.svelte";
  import Icon from "../../Icon.svelte";

  let { value = $bindable(""), ...attributes }: HTMLInputAttributes & { value?: string } = $props();
  let shown = $state(false);
</script>

<span class="st-secret-wrap">
  <input {...attributes} class="st-input" type={shown ? "text" : "password"} bind:value autocomplete="off" spellcheck="false" />
  <button class="st-secret-eye" type="button" aria-label={shown ? t("Hide") : t("Show")} aria-pressed={shown} onclick={() => (shown = !shown)}>
    <Icon name={shown ? "eye-off" : "eye"} size={14} />
  </button>
</span>
