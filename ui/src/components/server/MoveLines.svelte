<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import { server } from "../../lib/server/store.svelte";
  import { toast } from "../../lib/toast.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  /** In the Lines sheet the row uses the Lines look; in Settings it is a card. */
  let { inLines = false }: { inLines?: boolean } = $props();
  const lines = useLines();
  let step = $state<"idle" | "ask" | "moving" | "failed">("idle");
  const offered = $derived(server.online && !!server.info && server.info.migratedAt === null);
  const title = $derived(t("Move lines to the server"));
  const description = $derived(t("They keep running while this computer is off. Your memory pages move with them, and they cannot be moved back."));

  async function move() {
    step = "moving";
    const ok = await server.move();
    step = ok ? "idle" : "failed";
    if (!ok) return;
    toast.show(t("Your lines are on the server."));
    await Promise.all([lines.run.directories.refresh(), lines.refresh()]);
  }
</script>

{#snippet controls()}
  {#if step === "ask"}
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (step = "idle")}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary st-btn--sm" type="button" onclick={move}>{t("Move")}</button>
  {:else if step === "moving"}
    <span class="busy" role="status"><span class="dot" aria-hidden="true"></span>{t("Moving your lines")}</span>
  {:else}
    <button class="st-btn st-btn--sm" type="button" onclick={() => (step = "ask")}>{t("Move lines")}</button>
  {/if}
{/snippet}
{#snippet failure()}
  <p class="st-error ln-error" role="alert">{t("The lines were not moved and nothing changed on this computer. Check the connection and try again.")}{#if server.error} {server.error}{/if}</p>
{/snippet}

{#if offered || step === "moving" || step === "failed"}
  {#if inLines}
    <div class="ln-row ln-between">
      <span class="ln-copy"><strong class="ln-label">{title}</strong><span class="st-hint">{description}</span></span>
      <span class="ln-row">{@render controls()}</span>
    </div>
    {#if step === "failed"}{@render failure()}{/if}
  {:else}
    <div class="st-card">
      <SettingsRow {title} {description}>{@render controls()}</SettingsRow>
      {#if step === "failed"}<div class="st-row">{@render failure()}</div>{/if}
    </div>
  {/if}
{/if}

<style>
  .busy { display: inline-flex; align-items: center; gap: 8px; color: var(--text-2); font-size: 12.5px; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--warning); }
  @media (prefers-reduced-motion: no-preference) { .dot { animation: pulse 1s ease-in-out infinite alternate; } }
  @keyframes pulse { to { opacity: 0.35; } }
  p { margin: 0; }
</style>
