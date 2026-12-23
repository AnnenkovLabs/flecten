<script lang="ts">
  // The one row above the composer while a plan waits.
  import { t } from "../lib/i18n.svelte";
  import { type PlanModel, type PlanStart, savePlanToAtlas, startWithPlan } from "../lib/plan-elsewhere";
  import { callOf, planReview } from "../lib/plan-review.svelte";
  import type { PendingQuestionItem } from "../lib/run/questions.svelte";
  import { toast } from "../lib/toast.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";
  import ModelPicker from "./ModelPicker.svelte";

  let { item, start }: { item: PendingQuestionItem; start?: PlanStart | undefined } = $props();

  const draft = $derived(planReview.draft(callOf(item)));
  const count = $derived(draft.comments.length);
  const plan = $derived(item.question.questions[0]?.plan);
  const busy = $derived(Boolean(item.resolving));

  let trigger = $state<HTMLButtonElement>();
  let menu = $state(false);
  let elsewhere = $state(false);
  let chosen = $state<PlanModel>();
  let starting = $state(false);

  $effect(() => planReview.show(item));

  const failed = (error: unknown) => toast.error(error instanceof Error ? error.message : String(error));

  function pick(action: () => void): void {
    menu = false;
    action();
  }

  async function startNewChat(): Promise<void> {
    if (!plan || starting) return;
    starting = true;
    try {
      const chatId = await startWithPlan({ ...plan, text: draft.text ?? plan.text }, chosen);
      planReview.answer(item, { start: "chat", chatId });
    } catch (error) {
      failed(error);
    } finally {
      starting = false;
    }
  }

  async function save(): Promise<void> {
    if (!plan) return;
    try {
      await savePlanToAtlas({ ...plan, text: draft.text ?? plan.text }, start?.project ? "project" : "personal");
      toast.show(t("Saved to Atlas"));
    } catch (error) {
      failed(error);
    }
  }
</script>

<aside class="plan-dock" aria-label={t("Plan")}>
  <div class="plan-row">
    <span class="plan-wait" role="status"><Icon name="tasks" size={14} />{t("Plan is waiting")}</span>
    {#if elsewhere && start}
      <div class="plan-choices">
        <ModelPicker
          providers={start.providers}
          provider={chosen?.provider ?? start.provider}
          model={chosen?.model ?? start.model}
          ariaLabel={t("Model of the new chat")}
          onSelect={(provider, model) => (chosen = { provider, model })}
        />
        <button class="st-btn st-btn--quiet" type="button" disabled={starting} onclick={() => (elsewhere = false)}>
          {t("Cancel")}
        </button>
        <button class="st-btn st-btn--primary" type="button" disabled={busy || starting} onclick={startNewChat}>
          {starting ? t("Starting…") : t("Start in a new chat")}
        </button>
      </div>
    {:else}
      <div class="plan-choices">
        <button class="st-btn st-btn--quiet" type="button" disabled={busy || (count === 0 && draft.text === undefined)}
          onclick={() => planReview.answer(item, {})}>
          {count > 0 ? t("Request changes ({0})", [count]) : t("Request changes")}
        </button>
        <div class="plan-split">
          <button class="st-btn st-btn--primary" type="button" disabled={busy}
            onclick={() => planReview.answer(item, { start: "here" })}>
            {busy ? t("Sending…") : t("Start work")}
          </button>
          <button bind:this={trigger} class="st-btn st-btn--primary plan-more" type="button" disabled={busy}
            aria-label={t("More ways to start")} aria-haspopup="menu" aria-expanded={menu}
            onclick={() => (menu = !menu)}>
            <Icon name="chevron-down" size={13} />
          </button>
        </div>
      </div>
    {/if}
  </div>
  {#if item.error}<p class="plan-error" role="alert">{item.error}</p>{/if}
</aside>

{#if menu}
  <FloatingMenu role="menu" anchor={trigger ?? null} label={t("More ways to start")} width={264} maxHeight={320}
    align="end" onClose={() => (menu = false)} menuOpener={trigger}>
    <div class="plan-menu">
      <button type="button" role="menuitem" tabindex="-1"
        onclick={() => pick(() => planReview.answer(item, { start: "here" }))}>
        <span>{t("Start here")}</span><small>{t("Keeps this discussion")}</small>
      </button>
      <button type="button" role="menuitem" tabindex="-1"
        onclick={() => pick(() => planReview.answer(item, { start: "clean" }))}>
        <span>{t("Start with a clean context")}</span><small>{t("Compacts the discussion first")}</small>
      </button>
      {#if start}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => (elsewhere = true))}>
          <span>{t("Start in a new chat")}</span><small>{t("On a model you choose")}</small>
        </button>
      {/if}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => void save())}>
        <span>{t("Save to Atlas")}</span><small>{t("The plan keeps waiting")}</small>
      </button>
    </div>
  </FloatingMenu>
{/if}

<style>
  .plan-dock {
    position: relative;
    z-index: 2;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
    padding: 8px clamp(12px, 3vi, 28px);
  }
  .plan-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
    padding: 6px 6px 6px 14px;
    border-radius: calc(12px * var(--round));
    background: var(--surface);
    box-shadow: 0 0 0 1px var(--line-strong);
  }
  .plan-wait {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
  }
  .plan-choices {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    margin-inline-start: auto;
  }
  .plan-split {
    display: flex;
    gap: 1px;
  }
  .plan-split > :first-child {
    border-start-end-radius: 0;
    border-end-end-radius: 0;
  }
  .plan-more {
    padding-inline: 7px;
    border-start-start-radius: 0;
    border-end-start-radius: 0;
  }
  .plan-error {
    margin: 4px 0 0;
    color: var(--error);
    font-size: 12px;
  }
  .plan-menu {
    padding: 5px;
  }
  .plan-menu button {
    display: grid;
    width: 100%;
    padding: 6px 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text-body);
    font-size: 13px;
    font-weight: 500;
    text-align: start;
  }
  .plan-menu small {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .plan-menu button:hover,
  .plan-menu button:focus-visible {
    background: var(--raised-hover);
    color: var(--text);
    outline-offset: -2px;
  }
</style>
