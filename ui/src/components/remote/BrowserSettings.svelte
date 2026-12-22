<script lang="ts">
  import { onMount } from "svelte";
  import { z } from "zod";
  import { RemoteDeviceSchema, RemotePushSubscriptionSchema, type RemoteDevice } from "../../../../shared/remote";
  import { t } from "../../lib/i18n.svelte";
  import type { MessageKey } from "../../lib/i18n/catalogs";
  import { json, request } from "../../lib/remote/api";
  import { remote, deviceLabel } from "../../lib/remote/state.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import DeviceList from "./DeviceList.svelte";

  let devices = $state<RemoteDevice[]>([]);
  let failed = $state<MessageKey>();
  let busy = $state(false);
  const install = ["iPad", "iPhone"].includes(deviceLabel()) &&
    !matchMedia("(display-mode: standalone)").matches && !("standalone" in navigator && navigator.standalone);
  const supported = "Notification" in window && "PushManager" in window && "serviceWorker" in navigator && remote.session?.vapidPublicKey;
  let permission = $state(supported ? Notification.permission : "default");
  let enabled = $state(false);
  const hint = $derived(install ? t("To get notifications, tap Share, then Add to Home Screen, and open Flecten from there.")
    : !supported ? t("Not supported") : permission === "denied" ? t("Notifications are blocked. Allow notifications in your browser’s site settings.") : "");

  async function refresh() {
    const result = await (await request("/api/devices")).json();
    devices = z.object({devices: z.array(RemoteDeviceSchema)}).parse(result).devices;
    enabled = !!devices.find(device => device.id === remote.session?.device.id)?.push;
  }
  async function revoke(id:string) {
    failed = undefined;
    try {
      if (id === remote.session?.device.id) {
        await request("/api/logout", {method:"POST"});
        remote.session = null;
      } else {
        await request("/api/devices/" + encodeURIComponent(id), {method:"DELETE"});
        await refresh();
      }
    } catch { failed = "Could not disconnect the device. Try again."; }
  }
  async function toggle() {
    if (!supported) return;
    busy = true;
    failed = undefined;
    const off = enabled;
    try {
      if (!enabled) {
        permission = await Notification.requestPermission();
        if (permission !== "granted") return;
      }
      const registration = await navigator.serviceWorker.ready;
      const manager = registration.pushManager;
      if (enabled) {
        await request("/api/push", {method:"DELETE"});
        await (await manager.getSubscription())?.unsubscribe();
      } else {
        const subscription = await manager.subscribe({userVisibleOnly:true, applicationServerKey:supported});
        await request("/api/push", json("PUT", RemotePushSubscriptionSchema.parse(subscription.toJSON())));
      }
      await refresh();
    } catch {
      failed = off ? "Could not turn notifications off. Try again." : "Could not turn notifications on. Try again.";
      // The server may have taken its half of the change: show what it holds.
      await refresh().catch(() => undefined);
    }
    finally { busy = false; }
  }
  onMount(() => { void refresh().catch(() => failed = "Could not load the devices. Reload the page."); });
</script>

<section class="settings-section">
  <h2>{t("Remote access")}</h2>
  {#if failed}<p class="st-error" role="alert">{t(failed)}</p>{/if}
  <div class="st-card">
    <SettingsRow title={t("Notifications on this device")} description={hint}>
      {#if !hint}
        <label class="st-switch">
          <input type="checkbox" aria-label={t("Notifications on this device")} checked={enabled} disabled={busy} onchange={async (event) => {
            const input = event.currentTarget;
            await toggle();
            input.checked = enabled;
          }} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {/if}
    </SettingsRow>
  </div>
  <DeviceList {devices} {revoke} />
</section>
