<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { browser, remote } from "../../lib/remote/state.svelte";
  import { relativeTime } from "../../lib/ui-polish";

  let { detail = false, connected = true, quiet = false }: {detail?:boolean; connected?:boolean; quiet?:boolean} = $props();
  let now = $state(new Date());
  const phase = $derived(browser ? remote.phase : connected ? "live" : "reconnecting");
  const label = $derived(phase === "live" ? t("Live") : phase === "reconnecting" ? t("Reconnecting") : t("Computer offline"));
  onMount(() => {
    if (!detail) return;
    const timer = setInterval(() => now = new Date(), 15000);
    return () => clearInterval(timer);
  });
</script>

{#if detail}
  {#if phase === "offline"}
    <div class="offline-note" role="alert">{label} · {t("Last seen {0}", [relativeTime(new Date(remote.lastSeen).toISOString(), now)])}</div>
  {/if}
{:else if !quiet || phase !== "live"}
  <span class="connection {phase}" role="status" aria-label={label} data-tooltip={label}>
    <span class="dot"></span><span class="word">{label}</span>
  </span>
{/if}

<style>
  .connection { display:inline-flex; gap:8px; align-items:center; padding:0 12px; color:var(--text-2); font-size:12px; }
  .dot { width:6px; height:6px; border-radius:50%; background:var(--success); }
  .reconnecting .dot { background:var(--warning); }
  .offline .dot { background:var(--error); }
  .offline-note { color:var(--error); padding:8px 16px; font-size:13px; }
  @media (width < 720px) { .word { display:none; } }
  @media (prefers-reduced-motion:no-preference) {
    .reconnecting .dot { animation:pulse 1s ease-in-out infinite alternate; }
  }
  @keyframes pulse { to { opacity:0.35; } }
</style>
