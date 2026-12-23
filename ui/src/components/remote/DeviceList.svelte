<script lang="ts">
  import { onMount } from "svelte";
  import type { RemoteDevice } from "../../../../shared/remote";
  import { t } from "../../lib/i18n.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import Icon from "../Icon.svelte";

  let { devices, revoke, add }: {
    devices: RemoteDevice[];
    revoke: (id:string) => void;
    add?: (() => void) | undefined;
  } = $props();
  const icons = { phone: "phone", browser: "browser", computer: "desktop" } as const;
  let confirm = $state("");
  let now = $state(new Date());
  onMount(() => {
    const timer = setInterval(() => now = new Date(), 30000);
    return () => clearInterval(timer);
  });
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Devices")}</h3>
  <div class="devices">
    {#each devices as device (device.id)}
      <div class="device">
        <span class="glyph" class:online={device.online}><Icon name={icons[device.kind]} size={24} /></span>
        <span class="name">{device.label}</span>
        <span class="seen">
          {device.online ? t("Online") : t("Last seen {0}", [relativeTime(device.lastSeenAt,now)])}
          {#if device.push}<span role="img" aria-label={t("Notifications")}><Icon name="bell" size={12} /></span>{/if}
        </span>
        {#if confirm === device.id}
          <span class="confirm">
            <button class="st-btn st-btn--quiet st-btn--sm" onclick={() => confirm = ""}>{t("Cancel")}</button>
            <button class="st-btn st-btn--danger st-btn--sm" onclick={() => { confirm = ""; revoke(device.id); }}>{t("Confirm")}</button>
          </span>
        {:else}
          <button class="st-btn st-btn--quiet st-btn--sm" onclick={() => confirm = device.id}>{t("Disconnect")}</button>
        {/if}
      </div>
    {/each}
    {#if add}
      <button type="button" class="device add" onclick={add}>
        <span class="glyph"><Icon name="plus" size={24} /></span>
        <span class="name">{t("Pair a device")}</span>
      </button>
    {:else if !devices.length}
      <p class="st-hint">{t("No devices yet.")}</p>
    {/if}
  </div>
</div>

<style>
  .devices { display:grid; grid-template-columns:repeat(auto-fill, minmax(150px, 1fr)); gap:var(--space-2); }
  .device { display:flex; flex-direction:column; align-items:center; gap:4px; min-width:0; padding:16px 12px 10px; border-radius:calc(12px * var(--round)); background:var(--surface); box-shadow:inset 0 0 0 1px var(--line); text-align:center; }
  .glyph { position:relative; color:var(--text-2); margin-bottom:4px; }
  .online::after { content:""; position:absolute; right:-6px; top:-2px; width:8px; height:8px; border-radius:50%; background:var(--success); }
  .name { max-width:100%; color:var(--text); font-size:13px; font-weight:500; overflow-wrap:anywhere; }
  .seen { display:flex; align-items:center; gap:4px; flex:1; color:var(--muted); font-size:12px; }
  .confirm { display:flex; flex-wrap:wrap; justify-content:center; gap:4px; }
  .add { justify-content:center; min-height:132px; background:transparent; box-shadow:none; border:1px dashed var(--line-strong); }
  .add:hover { background:var(--surface); }
  .add:focus-visible { outline:2px solid var(--primary); outline-offset:2px; }
</style>
