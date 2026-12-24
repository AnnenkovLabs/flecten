<script lang="ts">
  import { onMount } from "svelte";
  import { renderSVG } from "uqr";
  import { RemotePairingSchema, type RemoteDevice, type RemotePairing, type RemoteRoute } from "../../../../shared/remote";
  import type { DesktopBridge } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { groupedCode } from "../../lib/remote/state.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Dialog from "../Dialog.svelte";
  import "../settings/web-search-settings.css";

  let { api, devices, routes, close, vr = false }: {
    api: NonNullable<DesktopBridge["remote"]>;
    devices: RemoteDevice[];
    routes: RemoteRoute[];
    close: () => void;
    /** Links lead to the VR page. Immersive VR needs a secure address, so plain LAN links are left out. */
    vr?: boolean;
  } = $props();
  let original = $state<string[]>([]);
  let pairing = $state<RemotePairing>();
  let now = $state(Date.now());
  let failed = $state(false);
  let loading = $state(false);
  const connected = $derived(devices.length > original.length && devices.find(device => !original.includes(device.id)));
  const seconds = $derived(pairing ? Math.ceil((Date.parse(pairing.expiresAt) - now) / 1000) : 0);
  const names = $derived({ lan: t("Same Wi-Fi"), tailscale: "Tailscale", "cloudflare-quick": "Cloudflare", "cloudflare-named": "Cloudflare" });
  const usable = $derived(vr ? routes.filter(route => route.kind !== "lan") : routes);
  const links = $derived(!vr ? pairing?.links ?? [] : (pairing?.links ?? []).flatMap(item => {
    const url = new URL(item.url);
    url.pathname = "/vr/";
    return url.protocol === "https:" ? [{ ...item, url: url.href }] : [];
  }));
  const kinds = $derived([...new Set(links.map(item => item.route))]);
  let chosen = $state("");
  const link = $derived(links.find(item => item.route === chosen) ?? links[0]);
  // What a person types in the headset: the address alone, the code goes in by hand there.
  const address = $derived(link && link.url.slice(0, link.url.length - new URL(link.url).hash.length));
  const qr = $derived(link && renderSVG(link.url, { border: 4, blackColor: "var(--text)", whiteColor: "var(--surface)" }));

  const starting = $derived(usable.find(route => route.status === "starting"));
  const urls = $derived(usable.flatMap(route => route.status === "on" && route.url ? [route.url] : []).join(" "));
  // The first code waits for every starting route. Later ones follow the addresses, so a failing route's retries keep the shown code.
  const target = $derived(starting && !pairing ? "" : urls);

  async function generate() {
    failed = false;
    loading = true;
    try {
      pairing = RemotePairingSchema.parse(await api.pair());
      now = Date.now();
    }
    catch { failed = true; }
    finally { loading = false; }
  }
  onMount(() => {
    original = devices.map(device => device.id);
    const timer = setInterval(() => now = Date.now(), 1000);
    return () => clearInterval(timer);
  });
  $effect(() => {
    if (target) void generate();
    else pairing = undefined;
  });
  $effect(() => {
    if (!connected) return;
    const timer = setTimeout(close, 1500);
    return () => clearTimeout(timer);
  });
</script>

{#snippet code(value:string)}
  <div class="code">{groupedCode(value)} <CopyButton text={value} label={t("Copy")} /></div>
{/snippet}

<Dialog title={vr ? t("Connect a headset") : t("Pair a device")} onDismiss={close}>
  {#if connected}
    <p role="status">{t("Connected: {0}", [connected.label])}</p>
  {:else if failed && target}
    <p role="alert">{t("Could not create a pairing code. Press New code to try again.")}</p>
  {:else if !target && !starting && usable.some(route => route.status === "error")}
    <p role="alert">{t("No way to connect is working. Close this window to see what is wrong.")}</p>
  {:else if !target && !starting}
    <p class="st-hint">{vr ? t("VR needs a secure address. Turn on Cloudflare or Tailscale above.") : t("Pick a way to connect first.")}</p>
  {:else if !target || !link}
    <div class="loading" role="status">
      <span class="spinner" aria-hidden="true"></span>
      <span class="st-hint">{starting?.detail === "downloading" ? t("Downloading Cloudflare tunnel") : t("Starting")}</span>
    </div>
  {:else if pairing && seconds > 0}
    {#if vr}
      <p class="steps">{t("In the headset, open Browser, enter this address and press Enter VR. Then type the code at the table.")}</p>
    {/if}
    {#if kinds.length > 1}
      <div class="ways">
        <div class="ws-segmented" role="group" aria-label={t("Where can you connect from?")}>
          {#each kinds as kind (kind)}
            <button type="button" class="ws-seg-btn" class:is-on={link?.route === kind} aria-pressed={link?.route === kind} onclick={() => chosen = kind}>{names[kind]}</button>
          {/each}
        </div>
      </div>
    {/if}
    {#if vr}
      <div class="address">{address}</div>
      {@render code(pairing.code)}
    {/if}
    <div class="qr">{@html qr}</div>
    {#if !vr}{@render code(pairing.code)}{/if}
    {#each links.filter(item => item.route === link?.route) as item (item.url)}
      <div class="link"><span>{item.url}</span><CopyButton text={item.url} label={t("Copy")} /></div>
    {/each}
    <p class="st-hint">{t("The same link also adds this computer to Flecten on another computer.")}</p>
    <p class="st-hint">{t("Expires in {0}", [Math.floor(seconds/60) + ":" + String(seconds%60).padStart(2, "0")])}</p>
  {:else if pairing}
    <p role="status">{t("Expired")}</p>
  {/if}
  {#snippet actions()}
    <button class="st-btn st-btn--quiet" onclick={close}>{t("Close")}</button>
    {#if target && !connected && (failed || (link && seconds <= 0))}
      <button class="st-btn st-btn--primary" disabled={loading} onclick={generate}>{t("New code")}</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .qr, .qr :global(svg) { width:220px; height:220px; margin:auto; }
  .loading { display:flex; flex-direction:column; align-items:center; justify-content:center; gap:12px; min-height:220px; }
  .spinner { width:32px; height:32px; border:3px solid var(--line-strong); border-top-color:var(--primary); border-radius:50%; animation:spin 0.8s linear infinite; }
  @keyframes spin { to { transform:rotate(360deg); } }
  .ways { display:flex; justify-content:center; }
  .code,.link { display:flex; gap:8px; align-items:center; justify-content:center; }
  .code { font: 22px var(--font); }
  .address { font: 600 20px/1.35 var(--font); text-align:center; overflow-wrap:anywhere; text-wrap:balance; }
  .steps { text-wrap:pretty; }
  .link { font: 12px var(--font); color:var(--text-2); overflow-wrap:anywhere; }
  p { text-align:center; font-variant-numeric:tabular-nums; }
</style>
