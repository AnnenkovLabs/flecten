<script lang="ts">
  import { onMount } from "svelte";
  import App from "../../App.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { json, RemoteError, request, session } from "../../lib/remote/api";
  import { disconnect, startBrowser } from "../../lib/remote/bridge";
  import { remote, deviceLabel, groupedCode } from "../../lib/remote/state.svelte";
  import Icon from "../Icon.svelte";

  let ready = $state(false);
  let busy = $state(true);
  let code = $state("");
  let error = $state<"wrong" | "limit" | "offline" | null>(null);

  function normalize(value: string) {
    return value.toUpperCase().replaceAll("-", "").replaceAll(" ", "").slice(0, 12);
  }
  function edit(event: Event & {currentTarget: HTMLInputElement}) {
    const field = event.currentTarget;
    const cursor = normalize(field.value.slice(0, field.selectionStart ?? 0)).length;
    code = normalize(field.value);
    field.value = groupedCode(code);
    const index = groupedCode(code.slice(0, cursor)).length;
    field.setSelectionRange(index, index);
    error = null;
  }
  async function load(pair = false) {
    busy = true;
    error = null;
    try {
      if (pair) {
        await request("/api/pair", json("POST", {code, label: deviceLabel()}));
        code = "";
      }
      remote.session = await session();
      remote.disconnected = false;
      await startBrowser();
      ready = true;
    } catch (reason) {
      if (reason instanceof RemoteError && reason.status === 401) error = pair ? "wrong" : null;
      else error = reason instanceof RemoteError && reason.status === 429 ? "limit" : "offline";
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    const url = new URL(location.href);
    const hash = new URLSearchParams(url.hash.slice(1)).get("code");
    if (hash) {
      code = normalize(hash);
      url.hash = "";
      history.replaceState(history.state, "", url);
    }
    void load().then(() => {
      if (!remote.session && hash && !error) void load(true);
    });
    return disconnect;
  });
  $effect(() => {
    if (!remote.session && ready) {
      ready = false;
      disconnect();
    }
  });
</script>

{#if ready && remote.session}
  <App />
{:else}
  <main class="pairing">
    <form onsubmit={(event) => { event.preventDefault(); void load(error !== "offline"); }}>
      <div class="brand"><Icon name="mark" size={34} /><span translate="no">Flecten</span></div>
      {#if error === "offline"}
        <p role="alert">{t("Computer offline")}</p>
        <button class="st-btn st-btn--primary" disabled={busy}>{t("Retry")}</button>
      {:else}
        <label for="code">{t("Open Flecten on your computer: Settings, Remote access, Pair a device. Scan the code or type it here.")}</label>
        <input id="code" class="st-input" value={groupedCode(code)} oninput={edit} autocomplete="one-time-code"
          placeholder="XXXX XXXX XXXX" autocapitalize="characters" spellcheck="false" disabled={busy} />
        {#if error || remote.disconnected}
          <p role="alert">{error === "limit" ? t("Too many tries. Wait a minute.") : error === "wrong" ? t("Wrong or expired code.") : t("This device was disconnected from Flecten.")}</p>
        {/if}
        <button class="st-btn st-btn--primary" disabled={busy || code.length !== 12}>{t("Connect")}</button>
      {/if}
    </form>
  </main>
{/if}

<style>
  .pairing { display:grid; place-items:center; height:100dvh; overflow:auto; background:var(--bg); padding:24px; }
  form { display:grid; width:min(100%,360px); gap:16px; margin:auto; }
  .brand { display:flex; align-items:center; gap:12px; font-size:26px; font-weight:600; margin-bottom:8px; color:var(--primary); }
  .brand span { color:var(--text); }
  label { font-size:15px; line-height:1.6; color:var(--text-body); }
  input.st-input { font: 22px var(--font); height:56px; text-align:center; width:100%; }
  button.st-btn { min-height:46px; font-size:15px; }
  p { margin:0; color:var(--error); }
</style>
