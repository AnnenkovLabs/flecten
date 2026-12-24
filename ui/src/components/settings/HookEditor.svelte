<script lang="ts">
  import Select from "../controls/Select.svelte";
  import { HOOK_NAMES } from "../../../../shared/hooks";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { hookEventLabel, hookEventDescription, hookFieldIssue, hookLimit } from "../../lib/settings/hooks";
  import type { HookEvent } from "../../lib/settings/hooks";
  import type { HookCommandSettings } from "../../lib/types";
  import HookConditions from "./HookConditions.svelte";
  import HookTest from "./HookTest.svelte";

  let { hook, event, index, onchangeevent }: { hook: HookCommandSettings; event: HookEvent; index: number; onchangeevent: (target: HookEvent) => void } = $props();
  const uid = $props.id();
  const validation = $derived(hookFieldIssue(hook));
  const issue = $derived(validation?.message ?? "");
</script>

<div class="hook-editor">
  <fieldset disabled={settings.saving}>
    <div class="st-grid">
      <label class="st-field"><span class="st-label">{t("Name")}</span><input class="st-input" bind:value={hook.name} maxlength="120" placeholder={t("A name you will recognize")} /></label>
      <div class="st-field"><label class="st-label" for={`${uid}-event`}>{t("When")}</label><Select id={`${uid}-event`} data-hook-event class="st-select" value={event} onchange={(value) => onchangeevent(value as HookEvent)} options={HOOK_NAMES.map((name) => ({ value: name, label: hookEventLabel(name), disabled: name !== event && (settings.settings?.hooks?.[name].length ?? 0) >= hookLimit() }))} /></div>
      <div class="st-field span-2"><label class="st-label" for={`${uid}-action`}>{t("Action")}</label><Select id={`${uid}-action`} class="st-select" value={hook.type ?? "command"} onchange={(value) => { hook.type = value === "http" ? "http" : "command"; hook.responseFormat = value === "http" ? "json" : "text"; }} options={[{ value: "command", label: t("Run a command") }, { value: "http", label: t("Send an HTTP request") }]} /></div>
      {#if hook.type === "http"}
        <label class="st-field span-2"><span class="st-label">{t("HTTP URL")}</span><input class="st-input" type="url" bind:value={hook.url} placeholder="https://example.com/hooks/agent" spellcheck="false" aria-describedby={validation?.field === "url" ? `${uid}-issue` : undefined} aria-invalid={validation?.field === "url" ? "true" : undefined} /></label>
        <p class="st-hint span-2">{t("Sends a POST request containing the event data. Your endpoint can return a decision and additional context.")}</p>
      {:else}
        <label class="st-field span-2"><span class="st-label">{t("Command")}</span><textarea class="st-textarea" rows="2" bind:value={hook.command} placeholder="bun run scripts/check-tool.ts" spellcheck="false" data-settings-field={t("Hook command")} aria-describedby={validation?.field === "command" ? `${uid}-issue` : undefined} aria-invalid={validation?.field === "command" ? "true" : undefined}></textarea></label>
        <p class="st-hint span-2">{t("Runs in the project folder. Event data arrives as JSON on stdin. Exit 0 succeeds; exit 2 denies a blocking event.")}</p>
      {/if}
      <p class="st-hint span-2">{hookEventDescription(event)}</p>
    </div>
    {#if issue}<p id={`${uid}-issue`} class="st-error" role="alert">{issue}</p>{/if}
    <HookConditions {hook} {event} />
  </fieldset>
  <HookTest {hook} {event} {index} />
</div>

<style>
  .hook-editor, fieldset { display: grid; min-width: 0; gap: 16px; }
  fieldset { margin: 0; padding: 0; border: 0; }
  @media (max-width: 650px) { .st-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
