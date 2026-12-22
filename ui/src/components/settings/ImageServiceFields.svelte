<script lang="ts">
  import {
    IMAGE_PROTOCOLS,
    type ImageProtocol,
    type ImageServiceConfig,
    imageSecretKey,
    imageServiceMeta,
  } from "../../../../shared/image-generation";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import {
    IMAGE_PROTOCOL_LABELS,
    imageServiceIssue,
    imageServiceLabel,
    reusableImageProvider,
  } from "../../lib/settings/images";
  import { webSearchUrlError } from "../../lib/settings/web-search";
  import { apiKeyPrivacy } from "../../lib/twin/privacy.svelte";
  import type { HarnessSettings } from "../../lib/types";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    /** Empty for a service that is not added yet. */
    id: string;
    entry: ImageServiceConfig;
    config: HarnessSettings;
    mutate: (fn: (target: ImageServiceConfig) => void) => void;
  }
  type TextKey = "name" | "baseUrl" | "apiKeyEnv" | "proxy" | "chatModel" | "workflow";

  let { id, entry, config, mutate }: Props = $props();
  let showKey = $state(false);

  const meta = $derived(imageServiceMeta(id));
  const protocol = $derived(meta?.protocol ?? entry.protocol);
  const info = $derived(settings.info?.images?.find((service) => service.id === id));
  const clearing = $derived(settings.clearApiKeys.includes(imageSecretKey(id)));
  const stored = $derived(info?.keySource === "stored");
  const envName = $derived(entry.apiKeyEnv || meta?.apiKeyEnv || "");
  // Local servers and services without a fixed address need one typed in.
  const needsAddress = $derived(!meta?.baseUrl || meta.key !== "required");
  const urlError = $derived(webSearchUrlError(entry.baseUrl));
  const issue = $derived(imageServiceIssue(entry));
  const match = $derived(reusableImageProvider(id, config.providers));
  const shared = $derived.by(() => {
    const list = match ? [match] : [];
    const current = entry.provider;
    if (current && current !== match?.id)
      list.push({ id: current, name: config.providers[current]?.name || current });
    return list;
  });

  function setText(key: TextKey, value: string): void {
    mutate((target) => {
      if (value) target[key] = value;
      else delete target[key];
    });
  }

  function toggleClear(): void {
    const key = imageSecretKey(id);
    if (clearing) settings.clearApiKeys = settings.clearApiKeys.filter((item) => item !== key);
    else {
      settings.clearApiKeys = [...settings.clearApiKeys, key];
      mutate((target) => delete target.apiKey);
    }
  }

  function setKey(value: string): void {
    if (clearing) toggleClear();
    mutate((target) => {
      if (value) target.apiKey = value;
      else delete target.apiKey;
    });
  }

  function setProvider(value: string): void {
    mutate((target) => {
      if (!value) delete target.provider;
      else {
        target.provider = value;
        delete target.apiKey;
        delete target.baseUrl;
      }
    });
  }
</script>

{#snippet textField(key: TextKey, label: string, placeholder: string, error = "", wide = false)}
  <label class="st-field" class:wide>
    <span class="st-label">{label}</span>
    <input class="st-input" value={entry[key] ?? ""} {placeholder} spellcheck="false"
      aria-invalid={error ? "true" : undefined}
      oninput={(event) => setText(key, event.currentTarget.value)} />
    {#if error}<span class="st-error">{error}</span>{/if}
  </label>
{/snippet}

<div class="st-grid">
  {#if !meta}
    {@render textField("name", t("Name"), imageServiceLabel(id, entry))}
    <div class="st-field">
      <span class="st-label">{t("API format")}</span>
      <Select class="st-select" aria-label={t("API format")} value={entry.protocol}
        options={IMAGE_PROTOCOLS.map((value) => ({ value, label: IMAGE_PROTOCOL_LABELS[value] }))}
        onchange={(value) => mutate((target) => (target.protocol = value as ImageProtocol))} />
    </div>
  {/if}

  {#if shared.length > 0}
    <div class="st-field wide">
      <span class="st-label">{t("API key")}</span>
      <Select class="st-select" aria-label={t("API key")} value={entry.provider ?? ""}
        options={[
          ...shared.map((provider) => ({ value: provider.id, label: t("Use the key from {0}", [provider.name]) })),
          { value: "", label: t("Use a separate key") },
        ]}
        onchange={(value) => setProvider(value ?? "")} />
    </div>
  {/if}

  {#if !entry.provider}
    {#if meta?.key !== "none"}
      <div class="st-field wide">
        {#if shared.length === 0}<span class="st-label">{t("API key")}</span>{/if}
        <div class="key-line">
          <div class="st-secret-wrap" use:apiKeyPrivacy={showKey}>
            <input class="st-input" type={showKey ? "text" : "password"} aria-label={t("API key")}
              value={entry.apiKey ?? ""} autocomplete="off" spellcheck="false"
              placeholder={clearing ? t("key will be deleted") : stored ? t("key saved, enter a new one") : meta?.key === "required" ? "" : t("optional")}
              oninput={(event) => setKey(event.currentTarget.value)} />
            <button class="st-secret-eye" type="button" aria-pressed={showKey}
              aria-label={showKey ? t("Hide API key") : t("Show API key")}
              onclick={() => (showKey = !showKey)}>
              <Icon name={showKey ? "eye-off" : "eye"} size={14} />
            </button>
          </div>
          {#if stored || clearing}
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={toggleClear}>
              {clearing ? t("Keep") : t("Delete")}
            </button>
          {/if}
        </div>
        {#if clearing}
          <span class="st-hint">{t("The key will be deleted when you save.")}</span>
        {:else if info?.keySource === "env"}
          <span class="st-hint">{t("Source: variable {0}. It takes priority over the saved key.", [envName])}</span>
        {/if}
      </div>
    {/if}
    {#if needsAddress}
      {@render textField("baseUrl", t("API URL"), meta?.baseUrl || "https://api.example.com/v1", urlError, true)}
    {/if}
  {/if}

  {#if protocol === "openai-responses"}
    {@render textField("chatModel", t("Chat model"), "gpt-5.6", "", true)}
  {/if}

  {#if protocol === "comfyui"}
    <label class="st-field wide">
      <span class="st-label">{t("Workflow")}</span>
      <textarea class="st-textarea" rows="4" value={entry.workflow ?? ""} spellcheck="false"
        oninput={(event) => setText("workflow", event.currentTarget.value)}></textarea>
      <span class="st-hint">{t("Export it in API format and put {{prompt}}, {{width}}, {{height}}, {{seed}}, {{model}}, {{image}} where they belong. Without it the standard text to image workflow is used.")}</span>
    </label>
  {/if}

  <details class="more wide">
    <summary>{t("More")}<Icon name="chevron-down" size={14} class="more-chevron" /></summary>
    <div class="st-grid">
      {#if !entry.provider && meta?.key !== "none"}
        {@render textField("apiKeyEnv", t("Environment variable"), meta?.apiKeyEnv ?? "IMAGE_API_KEY")}
      {/if}
      <label class="st-field">
        <span class="st-label">{t("Wait without progress, sec")}</span>
        <input class="st-input" type="number" min="10" max="3600" value={entry.timeoutMs === undefined ? "" : entry.timeoutMs / 1000} placeholder="300"
          oninput={(event) => {
            const value = event.currentTarget.value;
            mutate((target) => {
              if (value) target.timeoutMs = Math.round(Number(value) * 1000);
              else delete target.timeoutMs;
            });
          }} />
      </label>
      {@render textField("proxy", t("Proxy"), "http://127.0.0.1:8080", "", true)}
    </div>
  </details>
  <!-- Fields show their own errors; this one is for the timeout, which may be folded away. -->
  {#if issue && entry.timeoutMs !== undefined && issue !== urlError}
    <span class="st-error wide" role="alert">{issue}</span>
  {/if}
</div>

<style>
  .wide { grid-column: 1 / -1; }
  .st-grid { align-items: start; }
  .key-line { display: flex; align-items: center; gap: 8px; }
  summary { display: inline-flex; align-items: center; gap: 4px; min-height: var(--control-h); color: var(--muted); font-size: 12px; font-weight: 500; list-style: none; cursor: pointer; user-select: none; }
  summary::-webkit-details-marker { display: none; }
  summary:hover { color: var(--text); }
  .more[open] summary :global(.more-chevron) { rotate: 180deg; }
  .more > .st-grid { padding-top: 4px; }
</style>
