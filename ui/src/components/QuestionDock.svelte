<script lang="ts">
  import { parseRecommendedLabel, type QuestionItem } from "../../../shared/question";
  import { t } from "../lib/i18n.svelte";
  import { answerQuestion, dismissQuestion } from "../lib/run/intents";
  import {
    buildQuestionAnswers,
    canSubmitQuestionDraft,
    isQuestionAnswered,
    type QuestionDraft,
    setQuestionCustomText,
    toggleQuestionOption,
  } from "../lib/run/question-draft";
  import type { PendingQuestionItem } from "../lib/run/questions.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    items: PendingQuestionItem[];
  }

  let { items }: Props = $props();
  const ordered = $derived([
    ...items.filter((item) => !item.question.background),
    ...items.filter((item) => item.question.background),
  ]);
  const active = $derived(ordered[0]);
  const isBackground = $derived(Boolean(active?.question.background));
  const questions = $derived(active?.question.questions ?? []);
  const total = $derived(questions.length);

  let step = $state(0);
  let draft = $state<QuestionDraft>({ selected: {}, custom: {} });
  let focusIndex = $state(0);
  let lastId = "";
  let customInput: HTMLInputElement | undefined = $state();

  $effect(() => {
    const id = active?.id ?? "";
    if (id === lastId) return;
    lastId = id;
    step = 0;
    draft = { selected: {}, custom: {} };
    focusIndex = 0;
  });

  const current: QuestionItem | undefined = $derived(questions[step] ?? questions[0]);
  const allowCustom = $derived(
    current ? current.allowCustom !== false || current.options.length === 0 : false,
  );
  const currentCustom = $derived(current ? (draft.custom[current.id] ?? "") : "");
  const busy = $derived(Boolean(active?.resolving));
  const isLast = $derived(step >= total - 1);
  const canSubmit = $derived(Boolean(active) && !busy && canSubmitQuestionDraft(draft, questions));

  function isChosen(q: QuestionItem, label: string): boolean {
    return (draft.selected[q.id] ?? []).includes(label);
  }

  function submit(): void {
    if (!active || busy) return;
    answerQuestion(active.sessionId, active.id, buildQuestionAnswers(draft, questions));
  }

  function dismiss(): void {
    if (!active || busy) return;
    dismissQuestion(active.sessionId, active.id);
  }

  function chooseOption(q: QuestionItem, label: string, advance = true): void {
    if (busy) return;
    const wasSelected = isChosen(q, label);
    draft = toggleQuestionOption(draft, q, label);
    if (q.multiple || !advance || wasSelected) return;
    const hasNote = (draft.custom[q.id] ?? "").trim().length > 0;
    if (hasNote) return;
    if (step < total - 1) {
      step += 1;
      focusIndex = 0;
    } else if (total === 1 && !allowCustom) {
      submit();
    }
  }

  function goStep(next: number): void {
    if (next < 0 || next >= total) return;
    step = next;
    focusIndex = 0;
  }

  function onWindowKeydown(event: KeyboardEvent): void {
    if (!active || !current || busy) return;
    if (event.isComposing || event.keyCode === 229) return;
    if (document.querySelector("dialog[open], :popover-open")) return;
    const target = event.target;
    const inText =
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      (target instanceof HTMLElement && target.isContentEditable);

    if (event.key === "Escape") {
      if (isBackground && inText && target !== customInput) return;
      event.preventDefault();
      event.stopPropagation();
      dismiss();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      if (canSubmit) {
        event.preventDefault();
        submit();
      }
      return;
    }
    if (inText) {
      if (event.key === "Enter" && target === customInput) {
        event.preventDefault();
        if (!isLast) goStep(step + 1);
        else if (canSubmit) submit();
      }
      return;
    }
    const count = current.options.length;
    if (event.key >= "1" && event.key <= "9") {
      const idx = Number.parseInt(event.key, 10) - 1;
      if (idx < count) {
        event.preventDefault();
        focusIndex = idx;
        const opt = current.options[idx];
        if (opt) chooseOption(current, opt.label);
        return;
      }
      if (idx === count && allowCustom) {
        event.preventDefault();
        customInput?.focus();
        return;
      }
    }
    if (event.key === "ArrowDown" && count > 0) {
      event.preventDefault();
      if (focusIndex < count - 1) focusIndex += 1;
      else if (allowCustom) customInput?.focus();
    } else if (event.key === "ArrowUp" && count > 0) {
      event.preventDefault();
      focusIndex = Math.max(0, focusIndex - 1);
    } else if (event.key === "ArrowLeft" && total > 1) {
      event.preventDefault();
      goStep(step - 1);
    } else if (event.key === "ArrowRight" && total > 1) {
      event.preventDefault();
      goStep(step + 1);
    } else if (event.key === " " && current.multiple && count > 0) {
      event.preventDefault();
      const opt = current.options[focusIndex];
      if (opt) chooseOption(current, opt.label, false);
    } else if (event.key === "Enter" && count > 0) {
      event.preventDefault();
      const opt = current.options[focusIndex];
      if (opt) chooseOption(current, opt.label);
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

{#if active && current}
  <aside class="q-dock" aria-label={t("Questions from agent")}>
    <section class="q-card">
      <header class="q-head">
        <span class="q-icon" aria-hidden="true"><Icon name="tasks" size={14} /></span>
        <span class="q-header">{current.header}</span>
        {#if isBackground}
          <span class="q-bg-badge">{t("Answer anytime")}</span>
        {/if}
        {#if total > 1}
          <div class="q-steps" aria-label={t("Question {0} of {1}", [step + 1, total])}>
            {#each questions as q, idx (q.id)}
              <button
                class="q-dash"
                class:is-active={idx === step}
                class:is-answered={isQuestionAnswered(draft, q.id)}
                type="button"
                aria-label={q.header}
                onclick={() => goStep(idx)}
              ></button>
            {/each}
          </div>
          <span class="q-counter">{step + 1} / {total}</span>
        {/if}
        <button
          class="q-close"
          type="button"
          disabled={busy}
          aria-label={t("Dismiss question")}
          data-tooltip={t("Dismiss (Esc)")}
          onclick={dismiss}
        >
          <Icon name="x" size={13} />
        </button>
      </header>

      <p class="q-prompt">{current.question}</p>

      {#if current.options.length > 0}
        <div
          class="q-options"
          role={current.multiple ? "group" : "radiogroup"}
          aria-label={current.question}
        >
          {#each current.options as option, idx (option.label)}
            {@const parsed = parseRecommendedLabel(option.label)}
            {@const checked = isChosen(current, option.label)}
            <button
              class="q-option"
              class:is-selected={checked}
              class:is-focused={focusIndex === idx}
              type="button"
              role={current.multiple ? "checkbox" : "radio"}
              aria-checked={checked}
              disabled={busy}
              onclick={() => {
                focusIndex = idx;
                chooseOption(current, option.label);
              }}
            >
              <span class="q-num" aria-hidden="true">{idx + 1}</span>
              <span class="q-mark" class:is-multi={current.multiple} class:is-checked={checked} aria-hidden="true">
                {#if checked}<Icon name="check" size={11} stroke={2.4} />{/if}
              </span>
              <span class="q-option-copy">
                <span class="q-option-title">
                  <span>{parsed.text}</span>
                  {#if parsed.recommended}
                    <span class="q-rec">{t("Recommended")}</span>
                  {/if}
                </span>
                {#if option.description}
                  <span class="q-option-desc">{option.description}</span>
                {/if}
              </span>
            </button>
          {/each}
        </div>
      {/if}

      {#if allowCustom}
        <div class="q-custom">
          {#if current.options.length > 0}
            <span class="q-num" aria-hidden="true">{current.options.length + 1}</span>
          {/if}
          <input
            bind:this={customInput}
            class="q-custom-input"
            type="text"
            maxlength="4000"
            disabled={busy}
            value={currentCustom}
            placeholder={current.options.length > 0 ? t("Or type your own answer…") : t("Type your answer…")}
            aria-label={t("Custom answer")}
            oninput={(e) => {
              draft = setQuestionCustomText(draft, current, e.currentTarget.value);
            }}
          />
        </div>
      {/if}

      {#if active.error}
        <p class="q-error" role="alert">{active.error}</p>
      {/if}

      <footer class="q-foot">
        <span class="q-hint">
          {#if current.multiple}
            {t("Select one or more options")}
          {:else if current.options.length > 0}
            {t("Press 1-{0} or click an option", [current.options.length])}
          {:else}
            {t("Press Enter to submit")}
          {/if}
        </span>
        <div class="q-actions">
          {#if total > 1 && step > 0}
            <button class="st-btn st-btn--quiet" type="button" disabled={busy} onclick={() => goStep(step - 1)}>
              {t("Back")}
            </button>
          {/if}
          <button class="st-btn st-btn--quiet" type="button" disabled={busy} onclick={dismiss}>
            {t("Dismiss")}
          </button>
          {#if !isLast}
            <button class="st-btn st-btn--primary" type="button" disabled={busy} onclick={() => goStep(step + 1)}>
              {t("Next")}
            </button>
          {:else}
            <button class="st-btn st-btn--primary" type="button" disabled={!canSubmit} onclick={submit}>
              {busy ? t("Sending…") : t("Submit")}
            </button>
          {/if}
        </div>
      </footer>
    </section>
  </aside>
{/if}

<style>
  .q-dock {
    position: relative;
    z-index: 2;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
    padding: 10px 28px 2px;
  }
  .q-card {
    display: grid;
    gap: 10px;
    padding: 13px 15px;
    border-radius: 12px;
    background: var(--surface);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.06),
      0 0 0 1px color-mix(in srgb, var(--primary) 32%, var(--line-strong)),
      0 10px 28px rgba(0, 0, 0, 0.28);
  }
  .q-head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .q-icon { display: grid; place-items: center; color: var(--primary); flex: none; }
  .q-header {
    color: var(--text); font-size: 13px; font-weight: 600;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .q-bg-badge {
    display: inline-flex; align-items: center; flex: none;
    padding: 1px 7px; border-radius: 999px;
    background: rgba(240, 239, 237, 0.06);
    box-shadow: 0 0 0 1px var(--line);
    color: var(--muted); font-size: 11px; font-weight: 500;
  }
  .q-steps { display: inline-flex; align-items: center; gap: 4px; margin-left: 6px; }
  .q-dash {
    width: 16px; height: 4px; border-radius: 999px; background: var(--line-strong);
    transition: background 150ms var(--ease);
  }
  .q-dash.is-answered { background: color-mix(in srgb, var(--primary) 55%, transparent); }
  .q-dash.is-active { background: var(--primary); }
  .q-counter {
    margin-left: auto; color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums;
  }
  .q-close {
    display: grid; place-items: center; width: 28px; height: 28px; margin-left: auto;
    border-radius: 6px; color: var(--muted);
    transition: background 150ms var(--ease), color 150ms var(--ease);
  }
  .q-counter + .q-close { margin-left: 2px; }
  .q-close:hover { background: var(--raised-hover); color: var(--text); }
  .q-prompt { margin: 0; color: var(--text-body); font-size: 14px; line-height: 1.5; text-wrap: pretty; }
  .q-options {
    display: grid; gap: 6px; max-height: 30dvh; overflow-y: auto; overscroll-behavior: contain;
  }
  .q-option {
    display: flex; align-items: flex-start; gap: 9px; width: 100%; min-height: 36px;
    padding: 8px 10px; border-radius: 8px; background: rgba(240, 239, 237, 0.025);
    box-shadow: 0 0 0 1px var(--line); color: var(--text-body); text-align: left;
    transition: background 150ms var(--ease), box-shadow 150ms var(--ease);
  }
  .q-option:hover, .q-option.is-focused {
    background: rgba(240, 239, 237, 0.055); box-shadow: 0 0 0 1px var(--line-strong);
  }
  .q-option.is-selected {
    background: color-mix(in srgb, var(--primary) 11%, transparent);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--primary) 48%, transparent);
  }
  .q-num {
    display: grid; place-items: center; width: 20px; height: 20px; margin-top: 1px; flex: none;
    border-radius: 5px; background: rgba(240, 239, 237, 0.06); color: var(--muted);
    font-family: var(--mono); font-size: 11px; font-variant-numeric: tabular-nums;
  }
  .q-mark {
    display: grid; place-items: center; width: 16px; height: 16px; margin-top: 3px; flex: none;
    border: 1.5px solid var(--line-strong); border-radius: 999px; color: var(--on-primary);
    transition: background 150ms var(--ease), border-color 150ms var(--ease);
  }
  .q-mark.is-multi { border-radius: 4px; }
  .q-mark.is-checked { border-color: var(--primary); background: var(--primary); }
  .q-option-copy { display: grid; gap: 2px; min-width: 0; flex: 1; }
  .q-option-title {
    display: flex; flex-wrap: wrap; align-items: center; gap: 6px;
    color: var(--text); font-size: 13.5px; font-weight: 500; line-height: 1.35;
  }
  .q-rec {
    display: inline-flex; align-items: center; padding: 1px 6px; border-radius: 999px;
    background: color-mix(in srgb, var(--primary) 16%, transparent);
    color: var(--primary); font-size: 11px; font-weight: 600;
  }
  .q-option-desc { color: var(--muted); font-size: 12.5px; line-height: 1.45; }
  .q-custom {
    display: flex; align-items: center; gap: 8px; padding: 4px 10px; border-radius: 8px;
    background: rgba(0, 0, 0, 0.16); box-shadow: 0 0 0 1px var(--line);
  }
  .q-custom:focus-within { box-shadow: 0 0 0 1.5px var(--primary); }
  .q-custom-input {
    width: 100%; min-height: 30px; border: 0; background: transparent;
    color: var(--text); font-size: 13px; outline: none;
  }
  .q-custom-input::placeholder { color: var(--muted); }
  .q-error { margin: 0; color: var(--error); font-size: 12.5px; }
  .q-foot {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between;
    gap: 8px; padding-top: 2px;
  }
  .q-hint { color: var(--muted); font-size: 12px; }
  .q-actions { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; }
</style>
