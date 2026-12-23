<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { ModelChoice } from "../../../../shared/model-choice";
  import { t } from "../../lib/i18n.svelte";
  import { overlayPresence } from "../../lib/overlay-presence";
  import type { RunStore } from "../../lib/run.svelte";
  import { skillCards as cards } from "../../lib/skill-cards.svelte";
  import Icon from "../Icon.svelte";
  import SkillCardsForm from "./SkillCardsForm.svelte";

  let { run }: { run: RunStore } = $props();

  const fallback = $derived<ModelChoice | undefined>(
    run.provider && run.model
      ? {
          provider: run.provider,
          model: run.model,
          ...(run.reasoning === "auto" ? {} : { reasoning: run.reasoning }),
          ...(run.variant ? { variant: run.variant } : {}),
        }
      : undefined,
  );
  const missing = $derived(cards.snapshot?.missing.length ?? 0);
  const title = $derived(
    cards.writing
      ? t("Writing skill metadata")
      : missing > 0
        ? t("Help agents find the right skill")
        : t("Skill metadata is ready"),
  );

  // The agent is busy and the user is waiting: the question interrupts nothing.
  $effect(() => {
    if (run.busy) untrack(() => void cards.offer());
  });
  onDestroy(() => cards.dispose());
</script>

{#if cards.open && cards.snapshot}
  <section class="skill-cards inline-popover" aria-labelledby="skill-cards-title" transition:overlayPresence>
    <header>
      <Icon name="spark" size={15} />
      <h2 id="skill-cards-title">{title}</h2>
      <button class="close" type="button" aria-label={t("Close")} onclick={() => cards.close()}><Icon name="x" size={13} /></button>
    </header>
    {#if cards.writing}
      <p>{t("You can close this window and keep working.")}</p>
    {:else if missing > 0}
      <p>{t("Flecten can describe when each of your skills helps and how it differs from similar ones, so the right one reaches the agent by itself. It usually takes about two minutes.")}</p>
      <p class="detail">{t("Skills without metadata: {0}. Their text is sent to the model you choose.", [missing])}</p>
    {:else}
      <p>{t("Agents now receive matching skills more accurately. New and edited skills will need metadata too.")}</p>
    {/if}
    <SkillCardsForm providers={run.info?.providers ?? []} {fallback} onLater={() => cards.close()} />
  </section>
{/if}

<style>
  .skill-cards {
    --overlay-offset: 0 -4px;
    position: fixed;
    top: 104px;
    right: 20px;
    z-index: 30;
    display: grid;
    gap: 10px;
    width: min(380px, calc(100vw - 40px));
    max-height: calc(100dvh - 124px);
    overflow-y: auto;
    padding: 14px;
    border-radius: calc(14px * var(--round));
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--line-strong), 0 12px 32px rgba(0, 0, 0, 0.35);
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.5;
  }
  header { display: flex; align-items: center; gap: 8px; color: var(--text); }
  h2 { flex: 1; min-width: 0; margin: 0; font-size: 13.5px; font-weight: 600; line-height: 1.35; text-wrap: balance; }
  p { margin: 0; text-wrap: pretty; }
  .detail { color: var(--muted); font-size: 12px; }
  .close {
    display: grid;
    flex: none;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
  }
  .close:hover { background: var(--raised-hover); color: var(--text); }
</style>
