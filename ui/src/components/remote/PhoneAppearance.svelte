<script lang="ts">
  import { appearance, setTextScale, TEXT_SCALE } from "../../lib/appearance.svelte";
  import { i18n, setLocale, t } from "../../lib/i18n.svelte";
  import { locales } from "../../lib/i18n/locales";
  import Select from "../controls/Select.svelte";
  import ScaleSlider from "../settings/ScaleSlider.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
</script>
<section class="settings-section">
  <h2>{t("Appearance")}</h2>
  <div class="st-card">
    <SettingsRow title={t("Interface language")}>
      <Select class="st-input" aria-label={t("Interface language")} value={i18n.locale}
        options={locales.map(locale => ({value:locale.id, label:locale.name, lang:locale.id}))} onchange={setLocale} />
    </SettingsRow>
    <ScaleSlider title={t("Text scale")} value={appearance.textScale} min={TEXT_SCALE.min} max={TEXT_SCALE.max}
      step={TEXT_SCALE.step} defaultValue={TEXT_SCALE.default} unit="%" onchange={setTextScale} />
  </div>
</section>
