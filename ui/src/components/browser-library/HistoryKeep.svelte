<script lang="ts">
  import { onMount } from "svelte";
  import { ask, library } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import Select from "../controls/Select.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  /** The setting is kept with the vault, so a locked vault hides it, not the history. */
  const privacy = new Load(() => ask("privacy", { action: "privacy.get" }));
  const DAYS = [0, 7, 30, 90, 365, 3650];
  const days = $derived(privacy.value?.historyDays ?? 90);
  const options = $derived(
    [...new Set([...DAYS, days])]
      .sort((a, b) => a - b)
      .map((value) => ({
        value,
        label: value ? t("Days: {0}", [formatNumber(value)]) : t("Keep nothing"),
      })),
  );

  async function set(historyDays: number): Promise<void> {
    const current = privacy.value;
    if (current)
      await privacy.change(() => library({ action: "privacy.save", privacy: { ...current, historyDays } }));
  }

  onMount(() => void privacy.load());
</script>

<div class="st-card">
  <SettingsRow title={t("Keep history")} description={privacy.error}>
    <Select class="st-input bl-keep" aria-label={t("Keep history")} value={days} {options} disabled={privacy.value === undefined || privacy.busy} onchange={(value) => void set(value)} />
  </SettingsRow>
</div>
