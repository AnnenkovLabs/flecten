<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { numberIssue } from "../../lib/settings/validation";
  import SettingsRow from "./SettingsRow.svelte";

  let { title, value, min, max, oninput }: {
    title: string;
    value: number;
    min: number;
    max: number;
    oninput: (value: number) => void;
  } = $props();
  const uid = $props.id();
  const issue = $derived(numberIssue(value, min, max, false));
</script>

<SettingsRow {title}>
  <div class="st-control-stack">
    <input class="st-input st-input--number" type="number" {min} {max} step="any" {value}
      aria-label={title} aria-invalid={issue ? "true" : undefined}
      aria-describedby={issue ? uid : undefined}
      oninput={(event) => oninput(event.currentTarget.valueAsNumber)} />
    {#if issue}<span id={uid} class="st-error" role="alert">{issue}</span>{/if}
  </div>
</SettingsRow>
