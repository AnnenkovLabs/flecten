<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    legend: string;
    type: "email" | "tel";
    max: number;
    values: string[];
  }

  let { legend, type, max, values = $bindable() }: Props = $props();
  /** The contract's limit for both lists. */
  const MOST = 20;
</script>

<fieldset class="bl-many">
  <legend class="st-label">{legend}</legend>
  {#each values as _, at (at)}
    <div class="bl-line">
      <input class="st-input bl-grow" {type} maxlength={max} autocomplete="off" aria-label={`${legend} ${at + 1}`} bind:value={values[at]} />
      <button class="st-icon-btn" type="button" aria-label={t("Remove {0}", [values[at] || `${legend} ${at + 1}`])} onclick={() => (values = values.filter((_, other) => other !== at))}>
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
  {#if values.length < MOST}
    <button class="st-btn st-btn--quiet st-btn--sm bl-start" type="button" onclick={() => (values = [...values, ""])}>
      <Icon name="plus" size={13} />{t("Add")}
    </button>
  {/if}
</fieldset>
