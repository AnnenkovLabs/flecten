<script lang="ts">
  import Select from "../controls/Select.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { voiceSetup } from "../../lib/voice-setup.svelte";
  import LocalVoiceSettings from "./LocalVoiceSettings.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  const config = $derived(settings.settings);
  const engine = $derived(config?.voice?.engine ?? "api");
  const language = $derived(config?.voice?.language ?? "auto");
  const providers = $derived(Object.entries(config?.providers ?? {}).filter(([, entry]) =>
    entry.protocol === "openai-chat" || entry.protocol === "openai-responses"));
  // A signed-in account picks the speech model and the language itself.
  const signIn = $derived(engine === "api" &&
    Boolean(config?.providers[config.voice?.provider || config.provider]?.signIn));

  const names = $derived(new Intl.DisplayNames([i18n.locale], { type: "language" }));
  const capitalized = (text: string): string => text.charAt(0).toLocaleUpperCase(i18n.locale) + text.slice(1);
  const languages = $derived.by(() => {
    const known = engine === "api" ? ["ru", "uk", "en"]
      : (voiceSetup.setup?.models.flatMap((model) => model.languages) ?? []);
    return [...new Set(language === "auto" ? known : [...known, language])]
      .map((value) => ({ value, label: capitalized(names.of(value) ?? value) }))
      .sort((a, b) => a.label.localeCompare(b.label, i18n.locale));
  });
  const found = $derived.by(() => {
    const codes = engine !== "api" && language === "auto" ? (voiceSetup.setup?.languages ?? []) : [];
    if (!codes.length) return "";
    const list = new Intl.ListFormat(i18n.locale, { type: "conjunction", style: "narrow" })
      .format(codes.map((code) => names.of(code) ?? code));
    return t("{0}: from your system and keyboard layouts", [capitalized(list)]);
  });

  function update(field: "provider" | "model" | "language" | "engine", value: string): void {
    if (!config) return;
    config.voice ??= { provider: "", model: "whisper-1", language: "auto" };
    if (field === "engine") {
      if (value !== "api" && value !== "local") return;
      config.voice.engine = value;
      if (value === "local") config.voice.local ??= {};
    } else config.voice[field] = value;
  }

  function chooseModel(model: string): void {
    if (config?.voice) config.voice.local = { model };
  }
</script>

{#if config}
  <div class="st-group" id="voice-input">
    <h3 class="st-group-title">{t("Voice input")}</h3>
    <div class="st-card">
      <SettingsRow title={t("Speech recognition")}>
        <Select class="st-input" aria-label={t("Recognition engine")} value={engine}
          options={[{ value: "api", label: t("Via provider") }, { value: "local", label: t("On this computer") }]}
          onchange={(value) => update("engine", value)} />
      </SettingsRow>
      {#if engine === "api"}
        <SettingsRow title={t("Speech recognition provider")} description={signIn ? "" : t("Audio is sent to the selected provider.")}>
          <Select class="st-input" aria-label={t("Speech recognition provider")}
            value={config.voice?.provider ?? ""}
            options={[{ value: "", label: t("Current provider") }, ...providers.map(([id, entry]) => ({ value: id, label: entry.name ?? id }))]}
            onchange={(value) => update("provider", value)} />
        </SettingsRow>
        {#if !signIn}
          <SettingsRow title={t("Speech recognition model")}>
            <input class="st-input" aria-label={t("Speech recognition model")} value={config.voice?.model ?? "whisper-1"}
              oninput={(event) => update("model", event.currentTarget.value)} />
          </SettingsRow>
        {/if}
      {/if}
      {#if !signIn}
        <SettingsRow title={t("Speech language")} description={found}>
          <Select class="st-input" aria-label={t("Speech language")} value={language}
            options={[{ value: "auto", label: t("Auto") }, ...languages]}
            onchange={(value) => update("language", value)} />
        </SettingsRow>
      {/if}
      {#if engine !== "api"}
        <LocalVoiceSettings {language} chosen={config.voice?.local?.model} onchoose={chooseModel} />
      {/if}
    </div>
  </div>
{/if}
