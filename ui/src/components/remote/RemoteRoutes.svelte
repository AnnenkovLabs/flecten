<script lang="ts">
  import type { RemoteRoute, RemoteState, RemoteSettingsPatch } from "../../../../shared/remote";
  import { openExternal } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import type { IconName } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import "../settings/web-search-settings.css";

  let { snapshot, change }: { snapshot: RemoteState; change: (patch: RemoteSettingsPatch) => void } = $props();
  const lan = $derived(snapshot.routes.find(route => route.kind === "lan"));
  const tailscale = $derived(snapshot.routes.find(route => route.kind === "tailscale"));
  const cloud = $derived(snapshot.routes.find(route =>
    route.kind === "cloudflare-named" || route.kind === "cloudflare-quick"));
  const mode = $derived(!cloud || cloud.status === "off" || cloud.status === "unavailable" ? "off"
    : cloud.kind === "cloudflare-named" ? "named" : "quick");
  let named = $state(false);
  let token = $state("");
  let hostname = $state("");
  const shownMode = $derived(named ? "named" : mode);
  const modes = $derived([
    { mode: "quick", label: t("Temporary link") },
    { mode: "named", label: t("Own domain") },
  ] as const);

  function status(route?: RemoteRoute) {
    if (!route || route.status === "off") return "";
    if (route.detail === "downloading") return t("Downloading Cloudflare tunnel");
    if (route.detail === "download_failed") return t("Could not download Cloudflare tunnel. Retrying.");
    if (route.detail === "not_installed") return t("Not installed");
    if (route.detail === "not_logged_in") return t("Not signed in");
    if (route.detail === "port_in_use") return t("Port {0} is busy.", [snapshot.port]);
    if (route.detail === "token_missing") return t("Enter the tunnel token and hostname.");
    if (route.detail === "token_invalid") return t("Cloudflare rejected the tunnel token.");
    if (route.status === "starting") return t("Starting");
    if (route.status === "on") return t("Ready");
    // Left over: the tool behind this way to connect stopped.
    if (route.kind === "tailscale") return t("Tailscale stopped with an error. Check that it is running, then turn it off and on again.");
    return t(route.kind === "cloudflare-named"
      ? "The Cloudflare tunnel stopped. Check the token and hostname, then save again."
      : "The Cloudflare tunnel stopped. Turn it off and on again.");
  }
  function toggleCloud() {
    const off = shownMode !== "off";
    named = false;
    token = "";
    change({cloudflare:{mode: off ? "off" : "quick"}});
  }
</script>

{#snippet tile(icon:IconName, title:string, vendor:string, description:string, on:boolean, disabled:boolean, route:RemoteRoute|undefined, toggle:()=>void, download="")}
  <div class="route" class:on>
    <button type="button" class="route-main" aria-pressed={on} {disabled} onclick={toggle}>
      <span class="route-top">
        <Icon name={icon} size={22} />
        <span class="mark" aria-hidden="true">{#if on}<Icon name="check" size={12} stroke={2.6} />{/if}</span>
      </span>
      <span class="route-title">{title}</span>
      <span class="route-desc">{description}</span>
      <span class="route-vendor">{vendor}</span>
    </button>
    {#if status(route)}
      <p class="route-status" class:ready={route?.status === "on"} class:bad={route?.status === "error"} role="status">{status(route)}</p>
    {/if}
    {#if route?.detail === "not_installed" && download}
      <button type="button" class="st-btn st-btn--sm" onclick={() => openExternal(download)}>{t("Get {0}", [vendor === "Cloudflare" ? "cloudflared" : vendor])}</button>
    {/if}
  </div>
{/snippet}

<div class="st-group">
  <h3 class="st-group-title">{t("Where can you connect from?")}</h3>
  <div class="routes">
    {@render tile("wifi", t("Same Wi-Fi"), t("Local network"), t("While your phone is on this network. Not encrypted, so use a network you trust."),
      snapshot.lan, false, lan, () => change({lan: !snapshot.lan}))}
    {@render tile("key", t("Anywhere, private"), "Tailscale", t("Encrypted. Install the Tailscale app on your phone too."),
      !!tailscale && tailscale.status !== "off" && tailscale.status !== "unavailable",
      tailscale?.status === "unavailable", tailscale,
      () => change({tailscale: tailscale?.status === "off"}), "https://tailscale.com/download")}
    {@render tile("browser", t("Any browser"), "Cloudflare", t("A public web address. Nothing to install on your phone."),
      shownMode !== "off", cloud?.status === "unavailable", cloud, toggleCloud,
      "https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/")}
  </div>

  {#if shownMode !== "off"}
    <div class="st-card address">
      <div class="ws-segmented" role="group" aria-label={t("Web address")}>
        {#each modes as option (option.mode)}
          <button type="button" class="ws-seg-btn" class:is-on={shownMode === option.mode} aria-pressed={shownMode === option.mode} onclick={() => {
            named = option.mode === "named";
            if (!named) { token = ""; change({cloudflare:{mode:"quick"}}); }
          }}>{option.label}</button>
        {/each}
      </div>
      {#if shownMode === "quick"}
        <p class="st-hint">{t("The address changes every time. Devices must pair again after a restart.")}</p>
      {:else}
        <form onsubmit={(event) => {
          event.preventDefault();
          change({cloudflare:{mode:"named",hostname:hostname.trim(),...(token ? {token} : {})}});
          token = "";
          named = false;
        }}>
          <label class="st-field">{t("Tunnel token")}<input class="st-input" type="password" autocomplete="new-password" bind:value={token} required={mode !== "named"} /></label>
          <label class="st-field">{t("Hostname")}<input class="st-input" required bind:value={hostname} /></label>
          <span class="st-hint">{t("Point the hostname at {0} in the Cloudflare dashboard.", ["http://127.0.0.1:" + snapshot.port])}</span>
          <button class="st-btn">{t("Save")}</button>
        </form>
      {/if}
    </div>
  {/if}
</div>

<style>
  .routes { display:grid; grid-template-columns:repeat(auto-fit, minmax(170px, 1fr)); gap:var(--space-2); }
  .route { display:flex; flex-direction:column; align-items:flex-start; gap:8px; border-radius:calc(12px * var(--round)); background:var(--surface); box-shadow:inset 0 0 0 1px var(--line); transition:box-shadow var(--t-touch) var(--ease), background var(--t-touch) var(--ease); }
  .route.on { background:color-mix(in srgb, var(--primary) 7%, var(--surface)); box-shadow:inset 0 0 0 1.5px var(--primary); }
  .route > :not(.route-main) { margin:0 12px 12px; }
  .route-main { display:flex; flex:1; flex-direction:column; align-items:stretch; gap:6px; width:100%; padding:12px; border-radius:calc(12px * var(--round)); text-align:left; color:var(--text-2); }
  .route-main:disabled { opacity:0.55; }
  .route-main:focus-visible { outline:2px solid var(--primary); outline-offset:2px; }
  .route-top { display:flex; justify-content:space-between; align-items:center; margin-bottom:6px; }
  .on .route-top { color:var(--primary); }
  .mark { display:grid; place-items:center; width:18px; height:18px; border-radius:50%; box-shadow:inset 0 0 0 1px var(--line-strong); }
  .on .mark { background:var(--primary); color:var(--on-primary); box-shadow:none; }
  .route-title { color:var(--text); font-size:13.5px; font-weight:600; }
  .route-desc { flex:1; color:var(--muted); font-size:12px; line-height:1.45; text-wrap:pretty; }
  .route-vendor { color:var(--muted); font-size:11px; }
  .route-status { color:var(--warning); font-size:12px; overflow-wrap:anywhere; }
  .route-status.ready { color:var(--success); }
  .route-status.bad { color:var(--error); }
  .address { display:flex; flex-direction:column; align-items:flex-start; gap:10px; padding:12px; }
  .address > * + * { border-top:0; }
  form { display:flex; flex-direction:column; gap:10px; width:100%; }
  form button { align-self:flex-end; }
</style>
