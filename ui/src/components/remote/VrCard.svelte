<script lang="ts">
  import { onMount, tick } from "svelte";
  import { RemotePairingSchema, type RemoteState } from "../../../../shared/remote";
  import { type DesktopBridge, openExternal, requestAgent } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import type { AgentEvent } from "../../lib/types";
  import SettingsRow from "../settings/SettingsRow.svelte";

  type VoiceStatus = Extract<AgentEvent, { type: "response" }> & { speech?: { ready: boolean } };

  let { api, snapshot, connect }: {
    api: NonNullable<DesktopBridge["remote"]>;
    snapshot: RemoteState;
    connect: () => void;
  } = $props();
  let voice = $state<{ heard: boolean; spoken?: boolean | undefined }>();
  let failed = $state(false);
  // With the port taken, the local address belongs to another program, which must not get a code.
  const blocked = $derived(snapshot.routes.some(route => route.detail === "port_in_use"));
  const spoken = $derived(voice?.spoken ?? (settings.settings?.voice?.speech?.engine ?? "off") !== "off");
  const missing = $derived(!voice || (voice.heard && spoken) ? "" : voice.heard
    ? t("Spoken answers are not set up.")
    : spoken ? t("Speech recognition is not set up.") : t("Speech recognition and spoken answers are not set up."));

  onMount(async () => {
    try {
      const response = await requestAgent<VoiceStatus>({ type: "voice.status" });
      voice = { heard: true, spoken: response.speech?.ready };
    } catch {
      // The command fails only when recognition is not ready, and then says nothing about speech.
      voice = { heard: false };
    }
  });

  async function share() {
    failed = false;
    try {
      const { code } = RemotePairingSchema.parse(await api.pair());
      // The computer's own address is a secure context, so the browser allows screen capture there.
      await openExternal(`http://127.0.0.1:${snapshot.port}/vr/share.html#code=${code}`);
    } catch { failed = true; }
  }

  async function openVoice() {
    const target = voice?.heard ? "spoken-answers" : "voice-input";
    settings.requestedSection = "general";
    await tick();
    requestAnimationFrame(() => document.getElementById(target)?.scrollIntoView({ block: "start" }));
  }
</script>

<div class="st-group vr">
  <h3 class="st-group-title">{t("VR headset")}</h3>
  <div class="st-card">
    <div class="intro">
      <p>{t("Put on a Quest headset, sit at a table and talk to your agent.")}</p>
      <div class="actions">
        <button type="button" class="st-btn st-btn--primary" disabled={!snapshot.enabled} onclick={connect}>{t("Connect a headset")}</button>
        <button type="button" class="st-btn st-btn--quiet" disabled={!snapshot.enabled || blocked} onclick={share}>{t("Share a window with the headset")}</button>
      </div>
      {#if !snapshot.enabled}<p class="st-hint">{t("Turn on \"Allow access from other devices\" first.")}</p>{/if}
      {#if failed}<p class="st-error" role="alert">{t("Could not open the sharing page. Try again.")}</p>{/if}
    </div>
    {#if missing}
      <SettingsRow title={missing}>
        <button type="button" class="st-btn st-btn--quiet st-btn--sm" onclick={openVoice}>{t("Voice settings")}</button>
      </SettingsRow>
    {/if}
  </div>
</div>

<style>
  .intro { display:flex; flex-direction:column; align-items:flex-start; gap:12px; padding:16px; }
  .intro p { text-wrap:pretty; }
  .actions { display:flex; flex-wrap:wrap; gap:8px; }
</style>
