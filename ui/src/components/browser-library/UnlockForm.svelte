<script lang="ts">
  import { library } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";

  let { onUnlocked }: { onUnlocked: () => Promise<void> } = $props();
  let password = $state("");
  let busy = $state(false);
  let error = $state("");
  const id = $props.id();

  async function unlock(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      await library({ action: "vault.unlock", password }, 60_000);
      password = "";
      await onUnlocked();
    } catch (problem) {
      error = problemText(problem);
    } finally {
      busy = false;
    }
  }
</script>

<form class="bl-frame bl-unlock" onsubmit={unlock}>
  <label class="st-label" for={id}>{t("Locked. Enter your password to open it.")}</label>
  <div class="bl-line">
    <input {id} class="st-input" type="password" autocomplete="off" maxlength="1000" bind:value={password} />
    <button class="st-btn st-btn--primary" type="submit" disabled={busy || !password}>{t("Unlock")}</button>
  </div>
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
</form>
