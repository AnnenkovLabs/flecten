<script lang="ts">
  import { onMount } from "svelte";
  import Select from "../controls/Select.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { SPEECH_SPEED, speechDefaults, type SpeechEngine, type SpeechSettingsConfig, SUPERTONIC_VOICES } from "../../lib/voice-settings";
  import { cancelSpeech, checkSpeech, prepareSpeech, speechSetup } from "../../lib/voice-setup.svelte";
  import SettingsNumber from "./SettingsNumber.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  const config = $derived(settings.settings);
  const speech = $derived(config?.voice?.speech ?? speechDefaults());
  const providers = $derived(Object.entries(config?.providers ?? {}).filter(([, entry]) =>
    entry.protocol === "openai-chat" || entry.protocol === "openai-responses"));
  onMount(checkSpeech);
  function change(patch: Partial<SpeechSettingsConfig>): void {
    if (!config) return;
    config.voice ??= { provider: "", model: "whisper-1", language: "auto" };
    config.voice.speech = { ...speech, ...patch };
  }
  function changeEngine(engine: SpeechEngine): void {
    // Each engine has its own voice names, so a name the new one cannot know is replaced.
    const local = SUPERTONIC_VOICES.includes(speech.voice);
    change({ engine, voice: engine === "supertonic" && !local ? "F1" : engine === "api" && local ? "alloy" : speech.voice });
  }
</script>

{#if config}
  <div class="st-group" id="spoken-answers">
    <h3 class="st-group-title">{t("Spoken answers")}</h3>
    <div class="st-card">
      <SettingsRow title={t("Speech synthesis")}>
        <Select class="st-input" aria-label={t("Speech synthesis")} value={speech.engine}
          options={[{ value: "off", label: t("Off") }, { value: "supertonic", label: t("On this computer") }, { value: "api", label: t("Via provider") }]}
          onchange={(value) => changeEngine(value as SpeechEngine)} />
      </SettingsRow>
      {#if speech.engine === "api"}
        <SettingsRow title={t("Speech synthesis provider")} description={t("The reply text is sent to the selected provider.")}>
          <Select class="st-input" aria-label={t("Speech synthesis provider")} value={speech.provider ?? ""}
            options={[{ value: "", label: t("Current provider") }, ...providers.map(([id, entry]) => ({ value: id, label: entry.name ?? id }))]}
            onchange={(value) => change({ provider: value })} />
        </SettingsRow>
        <SettingsRow title={t("Speech synthesis model")}>
          <input class="st-input" aria-label={t("Speech synthesis model")} value={speech.model ?? ""} placeholder="tts-1"
            oninput={(event) => change({ model: event.currentTarget.value.trim() || undefined })} />
        </SettingsRow>
        <SettingsRow title={t("Voice")}>
          <input class="st-input" aria-label={t("Voice")} value={speech.voice}
            oninput={(event) => change({ voice: event.currentTarget.value })} />
        </SettingsRow>
      {:else if speech.engine === "supertonic"}
        <SettingsRow title={t("Voice")}>
          <Select class="st-input" aria-label={t("Voice")} value={speech.voice}
            options={SUPERTONIC_VOICES.map((id) => ({ value: id, label: t(id.startsWith("F") ? "Female {0}" : "Male {0}", [id.slice(1)]) }))}
            onchange={(value) => change({ voice: value })} />
        </SettingsRow>
      {/if}
      {#if speech.engine !== "off"}
        <SettingsNumber title={t("Speaking speed")} value={speech.speed}
          min={SPEECH_SPEED[speech.engine][0]} max={SPEECH_SPEED[speech.engine][1]}
          oninput={(value) => change({ speed: value })} />
      {/if}
      {#if speech.engine === "supertonic"}
        <SettingsRow title={t("Voice engine")} description={t("The install downloads about 400 MB. After that, speech is made on this computer.")}>
          {#if speechSetup.ready}
            <span class="st-hint" role="status">{t("Downloaded")}</span>
          {:else}
            <button type="button" class="st-btn" onclick={() => (speechSetup.job ? cancelSpeech() : void prepareSpeech())}>
              {speechSetup.job ? t("Cancel") : t("Download")}
            </button>
          {/if}
        </SettingsRow>
        {#if speechSetup.job}<p class="st-hint note" role="status">{t("Installing the engine…")}</p>{/if}
        {#if speechSetup.failure}<p class="st-hint st-error note" role="status">{speechSetup.failure}</p>{/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .note { padding: 0 12px 12px; overflow-wrap: anywhere; }
</style>
