<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import type { VaultState } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import ListState from "./ListState.svelte";
  import UnlockForm from "./UnlockForm.svelte";

  /** Shows what the vault keeps only while it is open. */
  let { children }: { children: Snippet<[VaultState, () => Promise<void>]> } = $props();
  const vault = new Load(() => ask("vault", { action: "vault.state" }));
  const refresh = (): Promise<void> => vault.load();
  let touched = Date.now();

  /** Reading a code every half minute must not hold the vault open for someone who left. */
  async function watch(): Promise<void> {
    const state = vault.value;
    if (!state || state.key !== "password" || state.locked) return;
    const minutes = state.lockAfterMinutes;
    if (minutes && Date.now() - touched > minutes * 60_000)
      await vault.change(() => library({ action: "vault.lock" }));
    else await refresh();
  }

  onMount(() => {
    void refresh();
    const timer = setInterval(() => void watch(), 10_000);
    return () => clearInterval(timer);
  });
</script>

<svelte:window onpointerdown={() => (touched = Date.now())} onkeydown={() => (touched = Date.now())} />

<ListState loaded={vault.value !== undefined} error={vault.error} onRetry={refresh}>
  {#if vault.value?.locked}
    <UnlockForm
      onUnlocked={() => {
        touched = Date.now();
        return refresh();
      }}
    />
  {:else if vault.value}
    {@render children(vault.value, refresh)}
  {/if}
</ListState>
