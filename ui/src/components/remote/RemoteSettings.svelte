<script lang="ts">
  import { onMount } from "svelte";
  import { type RemoteSettingsPatch, type RemoteState, RemoteStateSchema } from "../../../../shared/remote";
  import { getDesktop } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import type { MessageKey } from "../../lib/i18n/catalogs";
  import Icon from "../Icon.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import DeviceList from "./DeviceList.svelte";
  import PairDialog from "./PairDialog.svelte";
  import RemoteRoutes from "./RemoteRoutes.svelte";
  import VrCard from "./VrCard.svelte";

  const api = getDesktop()?.remote;
  let snapshot = $state<RemoteState>();
  let pairing = $state<"device" | "headset">();
  let failed = $state<MessageKey>();
  let reached = $state<number>();
  const reachable = $derived(!!snapshot?.routes.some(route => route.status === "on"));
  function update(value: RemoteState) {
    snapshot = RemoteStateSchema.parse(value);
    failed = undefined;
  }
  async function apply(action: Promise<RemoteState>, error: MessageKey) {
    try { update(await action); }
    catch { failed = error; }
  }
  function change(patch: RemoteSettingsPatch) {
    if (api) return apply(api.change(patch), "Could not save the change. Try again.");
  }
  async function test() {
    try {
      reached = (await api?.testPush())?.sent;
      failed = undefined;
    } catch { failed = "Could not send the notification. Try again."; }
  }
  $effect(() => {
    if (reached === undefined) return;
    const timer = setTimeout(() => reached = undefined, 4000);
    return () => clearTimeout(timer);
  });
  onMount(() => {
    if (!api) return;
    void apply(api.state(), "Could not load remote access. Close Settings and open it again.");
    return api.onState(update);
  });
</script>

{#snippet toggle(title:string, key:"enabled"|"keepAwake"|"background")}
  <label class="st-switch">
    <input type="checkbox" aria-label={title} checked={snapshot?.[key]} onchange={async (event) => {
      const input = event.currentTarget;
      await change({[key]:input.checked});
      // A failed save leaves the snapshot as it was, so the switch has to be put back by hand.
      input.checked = !!snapshot?.[key];
    }} />
    <span class="st-switch-track" aria-hidden="true"></span>
  </label>
{/snippet}

<section class="settings-section">
  <h2>{t("Remote access")}</h2>
  {#if failed}<p class="st-error" role="alert">{t(failed)}</p>{/if}
  {#if snapshot && api}
    <div class="st-card hero" class:live={snapshot.enabled && reachable}>
      <div class="link" aria-hidden="true">
        <Icon name="desktop" size={34} />
        <span class="wire"></span>
        <Icon name="phone" size={28} />
      </div>
      <div class="hero-row">
        <div class="st-row-copy">
          <span class="st-row-title">{t("Allow access from other devices")}</span>
          <span class="st-row-desc">{t("Your phone or another browser can use Flecten on this computer after you pair it.")}</span>
        </div>
        {@render toggle(t("Allow access from other devices"), "enabled")}
      </div>
    </div>
    {#if snapshot.enabled}
      <RemoteRoutes {snapshot} {change} />
    {/if}
    <VrCard {api} {snapshot} connect={() => { pairing = "headset"; }} />
    <DeviceList devices={snapshot.devices} revoke={id => apply(api.revoke(id), "Could not disconnect the device. Try again.")} add={snapshot.enabled ? () => { pairing = "device"; } : undefined} />
    {#if pairing && snapshot.enabled}
      <PairDialog {api} devices={snapshot.devices} routes={snapshot.routes} vr={pairing === "headset"} close={() => pairing = undefined} />
    {/if}
    {#if snapshot.enabled && snapshot.devices.some(device => device.push)}
      <div class="actions">
        <button class="st-btn st-btn--quiet" onclick={test}>{t("Send a test notification")}</button>
        {#if reached !== undefined}<span class="toast" role="status">{t("Devices reached: {0}", [reached])}</span>{/if}
      </div>
    {/if}
    <div class="st-group">
      <h3 class="st-group-title">{t("While you are away")}</h3>
      <div class="st-card">
        <SettingsRow title={t("Keep this computer awake while agents work")} description={t("A laptop can still go to sleep when its lid is closed.")}>
          {@render toggle(t("Keep this computer awake while agents work"), "keepAwake")}
        </SettingsRow>
        <SettingsRow title={t("Keep Flecten running after closing the window")} description={snapshot.background ? "" : t("Remote access stops when you close Flecten.")}>
          {@render toggle(t("Keep Flecten running after closing the window"), "background")}
        </SettingsRow>
      </div>
    </div>
  {/if}
</section>

<style>
  .hero { padding:20px 12px 12px; }
  .hero > * + * { border-top:0; }
  .link { display:flex; align-items:center; justify-content:center; gap:12px; margin-bottom:12px; color:var(--muted); }
  .wire { width:120px; border-top:2px dashed var(--line-strong); }
  .live .link { color:var(--primary); }
  .live .wire { border-top:2px solid var(--primary); }
  .hero-row { display:flex; align-items:center; gap:16px; }
  .actions { display:flex; align-items:center; gap:12px; flex-wrap:wrap; }
  .toast { border-radius:calc(8px * var(--round)); background:var(--raised); padding:8px 12px; font-size:13px; }
</style>
