<script lang="ts">
  import type { Computer, ComputerErrorCode } from "../../../../shared/computers";
  import { splitLink } from "../../lib/computers/link";
  import { computers } from "../../lib/computers/store.svelte";
  import { computerErrorText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  let { onAdded }: { onAdded: (computer: Computer) => void } = $props();
  let link = $state("");
  let code = $state("");
  let pending = $state(false);
  let failure = $state<{ code: ComputerErrorCode | undefined; message: string }>();
  const parsed = $derived(splitLink(link));
  const needsCode = $derived(parsed.web && !parsed.code);
  const ready = $derived(!!parsed.url && (!needsCode || !!code.trim()) && !pending);

  async function connect(): Promise<void> {
    if (!ready) return;
    failure = undefined;
    if (!parsed.web) {
      failure = { code: "bad_address", message: "" };
      return;
    }
    pending = true;
    const computer = await computers.pair(parsed.url, parsed.code || code.trim());
    pending = false;
    if (!computer) {
      failure = { code: computers.errorCode, message: computers.error };
      return;
    }
    link = "";
    code = "";
    onAdded(computer);
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void connect();
  }

  function typed(event: Event & { currentTarget: HTMLInputElement }): void {
    link = event.currentTarget.value;
    failure = undefined;
    const pasted = event instanceof InputEvent && event.inputType === "insertFromPaste";
    if (pasted && splitLink(link).code) void connect();
  }
</script>

<form class="st-group" onsubmit={submit}>
  <ol class="st-hint how">
    <li>{t("On the other computer open Flecten, Settings, Remote access.")}</li>
    <li>{t("Press Pair a device and copy the link.")}</li>
  </ol>
  <div class="st-card">
    <SettingsRow stacked title={t("Link from the other computer")}>
      <input class="st-input" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://" aria-label={t("Link from the other computer")} aria-invalid={!!failure} readonly={pending} value={link} oninput={typed} />
    </SettingsRow>
    {#if needsCode}
      <SettingsRow stacked title={t("Pairing code")}>
        <input class="st-input" autocomplete="off" spellcheck="false" aria-label={t("Pairing code")} aria-invalid={!!failure} readonly={pending} bind:value={code} />
      </SettingsRow>
    {/if}
  </div>
  {#if failure}
    <p class="st-error" role="alert">{computerErrorText(failure.code, parsed.url, failure.message)}</p>
  {/if}
  <div>
    <button class="st-btn st-btn--primary" type="submit" disabled={!ready} aria-busy={pending}>{pending ? t("Connecting") : t("Connect")}</button>
  </div>
</form>

<style>
  .st-group { gap: var(--space-3); }
  .how { display: grid; gap: 4px; margin: 0; padding-inline-start: 18px; line-height: 1.5; list-style: decimal; }
  p { margin: 0; }
</style>
