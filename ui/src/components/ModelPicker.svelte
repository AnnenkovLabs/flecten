<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { onMount, tick } from "svelte";
  import type { ContextView } from "../lib/context-meter.svelte";
  import { type CacheWarning, cacheWarning, sameSelection, type Selection } from "../lib/models/cache-warning";
  import {
    entryOf, levelOf, levelsOf, listModels, modelLabel, type ModelEntry, pickLevel, switchModel,
  } from "../lib/models/choice";
  import { type Favorite, favoriteChips, isSaved, pickerGroups } from "../lib/models/picker-list";
  import { supportsReasoning } from "../lib/models/reasoning-support";
  import {
    FAVORITES_LIMIT, type ModelRef, readFavorites, saveFavorites,
    readCollapsedProviders, saveCollapsedProviders,
  } from "../lib/model-picker-preferences";
  import { phone } from "../lib/phone.svelte";
  import { settings } from "../lib/settings.svelte";
  import { REASONING_LABELS } from "../lib/settings-utils";
  import { themeState } from "../lib/theme.svelte";
  import type { ProviderInfo, ReasoningChoice } from "../lib/types";
  import { useChat } from "../lib/run/chat-scope";
  import { MODEL_PICKER_EVENT, type ModelPickerDetail } from "../lib/ui-polish";
  import { toast } from "../lib/toast.svelte";
  import Icon from "./Icon.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";
  import LevelColumn from "./models/LevelColumn.svelte";
  import ModelList from "./models/ModelList.svelte";
  import ModelTrigger from "./models/ModelTrigger.svelte";
  import PickerFooter from "./models/PickerFooter.svelte";
  import FlexureScale from "./themes/flexure/FlexureScale.svelte";
  import { scaleWidth } from "../lib/themes/flexure/scale-paint";
  import "./model-picker.css";
  import "./models/levels.css";

  interface Props {
    providers: ProviderInfo[];
    provider: string;
    model: string;
    disabled?: boolean;
    placeholder?: string;
    ariaLabel?: string;
    /** Opens on the `/model` slash command. Only the composer picker listens. */
    listenOpenRequests?: boolean;
    onSelect: (provider: string, model: string) => void;
    /** With this the popup also chooses the reasoning level and the speed. */
    onReasoningChange?: ((value: ReasoningChoice) => void) | undefined;
    reasoning?: ReasoningChoice;
    variant?: string | undefined;
    onVariantChange?: ((value: string | undefined) => void) | undefined;
    /** The chat's context, so a change that drops the cache asks first. */
    context?: ContextView | undefined;
    onCompact?: (() => void) | undefined;
  }

  let {
    providers,
    provider,
    model,
    disabled = false,
    placeholder,
    ariaLabel,
    listenOpenRequests = false,
    onSelect,
    onReasoningChange,
    reasoning = "auto",
    variant,
    onVariantChange,
    context,
    onCompact,
  }: Props = $props();

  const pickerId = $props.id();
  const side = useChat();
  let open = $state(false);
  let query = $state("");
  let cursor = $state(0);
  let favorites = $state<ModelRef[]>([]);
  let collapsedProviders = $state<string[]>([]);
  let pending = $state<Selection>();
  let closeOnConfirm = false;
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let searchEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement>();

  const combined = $derived(Boolean(onReasoningChange));
  /** Flexure: the list itself is the scale of levels. */
  const scaled = $derived(combined && themeState.current === "flexure" && !phone.current);
  let scale = $state<FlexureScale>();
  const modelsOf = (id: string) => providers.find((entry) => entry.id === id)?.models ?? {};
  const activeProvider = $derived(providers.find((entry) => entry.id === provider));
  const activeModel = $derived(activeProvider?.models[model]);
  const activeLabel = $derived(model ? modelLabel(modelsOf(provider), model) : undefined);
  const label = $derived(providers.length === 0 ? t("Connect a model") : (activeLabel?.name ?? placeholder ?? t("Select a model")));

  const current = $derived<Selection>({ provider, model, reasoning, variant });
  const shown = $derived(pending ?? current);
  const shownModels = $derived(modelsOf(shown.provider));
  const shownEntry = $derived(entryOf(shownModels, shown.model));
  const levelSet = $derived(levelsOf(shownModels, shown.model));
  const level = $derived(levelOf(shownModels, shown.model, shown.reasoning));
  const speeds = $derived(Object.entries(shownModels[shown.model]?.variants ?? {}));
  const fixedLevel = $derived(shownModels[shown.model]?.variants?.[shown.variant ?? ""]?.reasoning);

  function levelText(models: ProviderInfo["models"], id: string, choice: ReasoningChoice): string {
    const set = levelsOf(models, id);
    const value = levelOf(models, id, choice);
    if (set.toggle) return value === "none" ? t("Off") : t("On");
    if (value !== "auto") return REASONING_LABELS[value] ?? value;
    return t("auto");
  }

  /** The trigger names a level only where the model really has one. */
  const triggerLevel = $derived.by(() => {
    if (activeLabel?.level) return { value: activeLabel.level, text: REASONING_LABELS[activeLabel.level] ?? activeLabel.level };
    if (!combined || !activeModel) return undefined;
    const models = modelsOf(provider);
    const value = levelOf(models, model, reasoning);
    if (value === "auto" && !activeModel.reasoning) return undefined;
    if (levelsOf(models, model).levels.length === 0) return undefined;
    return { value, text: levelText(models, model, reasoning) };
  });
  const fastSpeed = $derived(variant ? activeModel?.variants?.[variant] : undefined);
  const keepLabel = $derived(triggerLevel ? `${label} · ${triggerLevel.text}` : label);

  const searching = $derived(query.trim().length > 0);
  const groups = $derived(pickerGroups(providers, query, collapsedProviders));
  const flat = $derived(
    groups.filter((group) => group.expanded).flatMap((group) =>
      group.entries.map((entry) => ({ provider: group.provider.id, entry })),
    ),
  );
  const warning = $derived<CacheWarning | undefined>(
    pending ? cacheWarning(current, pending, modelsOf(pending.provider)[pending.model], context) : undefined,
  );
  const otherModel = $derived(
    Boolean(pending) &&
      (pending?.provider !== provider || !entryOf(modelsOf(provider), model)?.ids.includes(pending?.model ?? "")),
  );

  const quickFavorites = $derived(favoriteChips(providers, favorites));

  function isFavorite(providerId: string, entry: ModelEntry): boolean {
    return favorites.some((ref) => isSaved(ref, providerId, entry));
  }

  function toggleFavorite(providerId: string, entry: ModelEntry): void {
    favorites = isFavorite(providerId, entry)
      ? favorites.filter((ref) => !isSaved(ref, providerId, entry))
      : [{ provider: providerId, model: entry.family ?? entry.id }, ...favorites].slice(0, FAVORITES_LIMIT);
    saveFavorites(favorites);
  }

  function toggleProvider(id: string): void {
    collapsedProviders = collapsedProviders.includes(id)
      ? collapsedProviders.filter((entry) => entry !== id)
      : [...collapsedProviders, id];
    saveCollapsedProviders(collapsedProviders);
    cursor = 0;
  }

  function apply(next: Selection): void {
    const modelChanged = next.provider !== provider || next.model !== model;
    const target = modelsOf(next.provider)[next.model];
    // Choosing a model keeps a supported level and drops the speed on its own.
    const keptReasoning = !modelChanged || supportsReasoning(target, reasoning) ? reasoning : "auto";
    const keptVariant = modelChanged ? undefined : variant;
    if (modelChanged) onSelect(next.provider, next.model);
    if (next.reasoning !== keptReasoning) onReasoningChange?.(next.reasoning);
    if (next.variant !== keptVariant) onVariantChange?.(next.variant);
  }

  function propose(next: Selection, close: boolean): void {
    const same = sameSelection(current, next);
    const target = modelsOf(next.provider)[next.model];
    if (!same && cacheWarning(current, next, target, context)) {
      pending = next;
      closeOnConfirm = close;
      return;
    }
    pending = undefined;
    if (!same) apply(next);
    if (close) closePicker();
  }

  function choose(providerId: string, entry: ModelEntry, close: boolean): void {
    if (!combined) {
      const kept = providerId === provider && entry.ids.includes(model) ? model : entry.id;
      closePicker();
      onSelect(providerId, kept);
      return;
    }
    const needle = query.trim().toLowerCase();
    const typed = entry.family ? entry.ids.find((id) => id.toLowerCase() === needle) : undefined;
    // A click leaves the keyboard where the choice is, so Enter closes on it.
    cursor = Math.max(0, flat.findIndex((row) => row.provider === providerId && row.entry.ids.includes(entry.id)));
    searchEl?.focus();
    if (!typed && providerId === shown.provider && entry.ids.includes(shown.model)) {
      // A double click must not answer the cache question for the user.
      if (close) pending ? (closeOnConfirm = true) : closePicker();
      return;
    }
    const models = modelsOf(providerId);
    if (!typed && providerId === provider && entry.ids.includes(model)) {
      propose(current, close);
      return;
    }
    const picked = typed
      ? { model: typed, reasoning: "auto" as const }
      : switchModel(models, entry.id, levelOf(shownModels, shown.model, shown.reasoning));
    const speed = shown.variant && models[picked.model]?.variants?.[shown.variant] ? shown.variant : undefined;
    propose({ provider: providerId, ...picked, variant: speed }, close);
  }

  function chooseFavorite(favorite: Favorite): void {
    if (!favorite.level) return choose(favorite.ref.provider, favorite.entry, !combined);
    if (!combined) {
      closePicker();
      onSelect(favorite.ref.provider, favorite.ref.model);
      return;
    }
    propose({ provider: favorite.ref.provider, model: favorite.ref.model, reasoning: "auto", variant: undefined }, false);
  }

  function chooseOnScale(providerId: string, entry: ModelEntry, value: ReasoningChoice): void {
    const models = modelsOf(providerId);
    const picked = pickLevel(models, entry.id, value);
    const speed = shown.variant && models[picked.model]?.variants?.[shown.variant] ? shown.variant : undefined;
    searchEl?.focus();
    propose({ provider: providerId, ...picked, variant: speed }, true);
  }

  function chooseLevel(value: ReasoningChoice): void {
    propose({ ...shown, ...pickLevel(shownModels, shown.model, value) }, false);
  }

  function chooseSpeed(value: string | undefined): void {
    propose({ ...shown, variant: value }, false);
  }

  function confirm(): void {
    if (!pending) return;
    const next = pending;
    pending = undefined;
    apply(next);
    if (closeOnConfirm) closePicker();
    else searchEl?.focus();
  }

  function keep(): void {
    pending = undefined;
    searchEl?.focus();
  }

  function compactFirst(): void {
    closePicker();
    onCompact?.();
    toast.show(t("Compacting. Switch again when it finishes."));
  }

  function openPicker(): void {
    if (disabled) return;
    if (providers.length === 0) return settings.connectProvider();
    open = true;
    query = "";
    pending = undefined;
    collapsedProviders = readCollapsedProviders();
    favorites = readFavorites();
    const index = flat.findIndex((row) => row.provider === provider && row.entry.ids.includes(model));
    cursor = index >= 0 ? index : 0;
    void tick().then(() => {
      searchEl?.focus();
      scrollCursorIntoView();
    });
  }

  function closePicker(returnFocus = true): void {
    open = false;
    query = "";
    pending = undefined;
    if (returnFocus) void tick().then(() => triggerEl?.focus());
  }

  function toggle(): void {
    if (disabled) return;
    if (open) closePicker();
    else openPicker();
  }

  function moveCursor(next: number): void {
    if (flat.length === 0) return;
    cursor = Math.min(flat.length - 1, Math.max(0, next));
    scrollCursorIntoView();
  }

  function scrollCursorIntoView(): void {
    void tick().then(() => {
      listEl
        ?.querySelector<HTMLElement>(`[data-row-index="${cursor}"]`)
        ?.scrollIntoView({ block: "nearest" });
    });
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    const popup = searchEl?.closest(".picker");
    const target = event.target as HTMLElement;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (pending) keep();
      else closePicker();
      return;
    }
    if (event.key === "Tab" && open) {
      const focusable = Array.from(
        popup?.querySelectorAll<HTMLElement>("[data-picker-focus]:not(:disabled)") ?? [],
      ).filter((element) => element.offsetParent !== null);
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (!first || !last) return;
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
      return;
    }
    const row = flat[cursor];
    const onPending = !row || (row.provider === pending?.provider && row.entry.ids.includes(pending?.model ?? ""));
    if (event.key === "Enter" && pending && !target.closest(".picker-warning") && (target !== searchEl || onPending)) {
      event.preventDefault();
      confirm();
      return;
    }
    if (event.key === "ArrowLeft" && target.closest(".level-column")) {
      event.preventDefault();
      searchEl?.focus();
      return;
    }
    // Typing always searches, wherever the focus is inside the popup.
    if (target !== searchEl && event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && !event.altKey) {
      searchEl?.focus();
      return;
    }
    if (target !== searchEl && !target.closest(".list")) return;
    const side = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (scaled && side && target === searchEl && !query && scale?.nudge(side)) {
      event.preventDefault();
      return;
    }
    if (event.key === "ArrowRight" && target === searchEl && searchEl.selectionStart === searchEl.value.length) {
      const radio = popup?.querySelector<HTMLElement>('.level-column [role="radio"][tabindex="0"]:enabled');
      if (!radio) return;
      event.preventDefault();
      radio.focus();
      return;
    }
    const step = { ArrowDown: cursor + 1, ArrowUp: cursor - 1, Home: 0, End: flat.length - 1 }[event.key];
    if (step !== undefined) {
      event.preventDefault();
      moveCursor(step);
      return;
    }
    if (event.key === "Enter" && target === searchEl) {
      if (!row) return;
      event.preventDefault();
      if (scaled) scale?.commit();
      else choose(row.provider, row.entry, true);
    }
  }

  $effect(() => {
    query;
    cursor = 0;
  });

  onMount(() => {
    favorites = readFavorites();
    collapsedProviders = readCollapsedProviders();
    if (!listenOpenRequests) return;
    const onOpenRequest = (event: Event): void => {
      const detail = (event as CustomEvent<ModelPickerDetail>).detail;
      if (detail?.chat !== side?.id) return;
      openPicker();
      if (detail?.query) query = detail.query;
    };
    window.addEventListener(MODEL_PICKER_EVENT, onOpenRequest);
    return () => window.removeEventListener(MODEL_PICKER_EVENT, onOpenRequest);
  });
</script>

<div class="model-picker" class:is-combined={combined}>
  <ModelTrigger
    bind:element={triggerEl}
    {label}
    {model}
    provider={activeProvider}
    level={triggerLevel}
    speed={fastSpeed}
    speedId={variant}
    {open}
    {disabled}
    {ariaLabel}
    onclick={toggle}
  />

  {#if open}
    <FloatingMenu
      anchor={triggerEl}
      label={t("Select model")}
      class={scaled ? `picker is-scale${flat.length <= 12 && !searching ? " is-short" : ""}` : "picker"}
      width={scaled ? scaleWidth(providers.flatMap((entry) => listModels(entry.models)).map((entry) => entry.name)) : combined ? 504 : 324}
      preferred={scaled ? "below" : "above"}
      maxHeight={scaled ? 480 : combined ? 400 : 328}
      align={scaled ? "end" : "start"}
      onClose={() => closePicker(false)}
      onkeydown={onKeydown}
    >
      <div class="search">
        <Icon name="search" size={14} />
        <input
          bind:this={searchEl}
          bind:value={query}
          data-picker-focus
          role="combobox"
          aria-expanded={open}
          aria-controls={groups.map((group) => `${pickerId}-models-${group.provider.id}`).join(" ") || undefined}
          aria-autocomplete="list"
          aria-activedescendant={flat[cursor] ? `${pickerId}-row-${cursor}` : undefined}
          placeholder={t("Search models or providers")}
          aria-label={t("Search models or providers")}
          spellcheck="false"
        />
      </div>

      <div class="picker-body">
        <div class="picker-models">
          {#if query.trim().length === 0 && quickFavorites.length > 0}
            <div class="quick">
              {#each quickFavorites as favorite (`${favorite.ref.provider} ${favorite.ref.model}`)}
                <button
                  class="quick-chip"
                  type="button"
                  data-picker-focus
                  data-tooltip={`${favorite.providerName} · ${favorite.ref.model}`}
                  onclick={() => chooseFavorite(favorite)}
                >
                  <span class="quick-star" aria-hidden="true"><Icon name="star" size={11} /></span>
                  <span class="quick-name">{favorite.level ? `${favorite.name} · ${REASONING_LABELS[favorite.level]}` : favorite.name}</span>
                </button>
              {/each}
            </div>
          {/if}

          {#if scaled}
            <FlexureScale id={pickerId} {groups} {cursor} {searching} {level} chosen={shown} {isFavorite} bind:this={scale}
              onToggleFavorite={toggleFavorite} onToggleProvider={toggleProvider} onPick={chooseOnScale} bind:element={listEl} />
          {:else}<ModelList
            id={pickerId}
            {groups}
            {cursor}
            {searching}
            activeProvider={provider}
            activeModel={model}
            pendingProvider={pending?.provider}
            pendingModel={pending?.model}
            {isFavorite}
            onChoose={choose}
            onToggleFavorite={toggleFavorite}
            onToggleProvider={toggleProvider}
            staysOpen={combined}
            bind:element={listEl}
          />{/if}
        </div>

        {#if combined && shownEntry && !scaled}
          <LevelColumn set={levelSet} {level} fixed={fixedLevel} onChoose={chooseLevel} />
        {/if}
      </div>

      {#if combined}
        <PickerFooter
          {warning}
          {otherModel}
          {keepLabel}
          onConfirm={confirm}
          onKeep={keep}
          onCompact={onCompact ? compactFirst : undefined}
          {speeds}
          speed={shown.variant}
          onSpeed={chooseSpeed}
        />
      {/if}
    </FloatingMenu>
  {/if}
</div>
