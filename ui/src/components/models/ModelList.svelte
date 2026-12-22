<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { modelCapabilities } from "../../lib/model-capabilities";
  import type { ModelEntry } from "../../lib/models/choice";
  import type { PickerGroup } from "../../lib/models/picker-list";
  import Icon from "../Icon.svelte";
  import ModelGlyph from "../ModelGlyph.svelte";

  interface Props {
    id: string;
    groups: PickerGroup[];
    cursor: number;
    searching: boolean;
    activeProvider: string;
    activeModel: string;
    pendingProvider: string | undefined;
    pendingModel: string | undefined;
    isFavorite: (provider: string, entry: ModelEntry) => boolean;
    onChoose: (provider: string, entry: ModelEntry, close: boolean) => void;
    onToggleFavorite: (provider: string, entry: ModelEntry) => void;
    onToggleProvider: (provider: string) => void;
    /** Keeps the popup open on a plain click: there is more to choose beside the list. */
    staysOpen: boolean;
    element?: HTMLDivElement | undefined;
  }
  let {
    id: pickerId, groups, cursor, searching, activeProvider, activeModel, pendingProvider, pendingModel,
    isFavorite, onChoose, onToggleFavorite, onToggleProvider, staysOpen, element = $bindable(),
  }: Props = $props();

  const offsets = $derived.by(() => {
    let total = 0;
    return groups.map((group) => {
      const offset = total;
      if (group.expanded) total += group.entries.length;
      return offset;
    });
  });
</script>

<div class="list" bind:this={element}>
  {#each groups as group, groupIndex (group.provider.id)}
    <div class="group">
      <button
        class="group-head"
        id={`${pickerId}-provider-${group.provider.id}`}
        type="button"
        data-picker-focus
        aria-expanded={group.expanded}
        aria-controls={`${pickerId}-models-${group.provider.id}`}
        disabled={searching}
        data-tooltip={searching ? t("Search shows all matches") : undefined}
        onclick={() => onToggleProvider(group.provider.id)}
      >
        <Icon name={group.expanded ? "chevron-down" : "chevron-right"} size={12} />
        <span class="group-name">{group.provider.name}</span>
        <span class="group-count" aria-label={t("{0} models", [group.entries.length])}>{group.entries.length}</span>
      </button>
      <div
        id={`${pickerId}-models-${group.provider.id}`}
        role="listbox"
        aria-labelledby={`${pickerId}-provider-${group.provider.id}`}
        hidden={!group.expanded}
      >
        {#if group.expanded}
          {#each group.entries as entry, index (entry.family ?? entry.id)}
            {@const rowIndex = (offsets[groupIndex] ?? 0) + index}
            {@const capabilities = modelCapabilities(entry.info)}
            {@const active = group.provider.id === activeProvider && entry.ids.includes(activeModel)}
            {@const favorite = isFavorite(group.provider.id, entry)}
            <div class="row-wrap" class:is-cursor={cursor === rowIndex}>
              <button
                class="row"
                class:is-active={active}
                class:is-pending={group.provider.id === pendingProvider && entry.ids.includes(pendingModel ?? "")}
                id={`${pickerId}-row-${rowIndex}`}
                data-row-index={rowIndex}
                type="button"
                role="option"
                tabindex="-1"
                aria-selected={active}
                data-tooltip={`${group.provider.name} · ${entry.family ?? entry.id}`}
                onclick={() => onChoose(group.provider.id, entry, !staysOpen)}
                ondblclick={() => onChoose(group.provider.id, entry, true)}
              >
                <ModelGlyph modelId={entry.family ?? entry.id} model={entry.info} provider={group.provider} size={16} />
                <span class="row-name">{entry.name}</span>
                {#if capabilities.length > 0}
                  <span class="row-capabilities" aria-label={capabilities.map((capability) => capability.label).join(", ")}>
                    {#each capabilities as capability (capability.label)}
                      <span data-tooltip={capability.label}><Icon name={capability.icon} size={13} /></span>
                    {/each}
                  </span>
                {/if}
                {#if active}
                  <span class="check"><Icon name="check" size={13} /></span>
                {/if}
              </button>
              <button
                class="star-btn"
                class:is-on={favorite}
                type="button"
                tabindex="-1"
                aria-label={favorite
                  ? t("Remove {0} from favorites", [entry.name])
                  : t("Add {0} to favorites", [entry.name])}
                aria-pressed={favorite}
                onclick={(event) => {
                  event.stopPropagation();
                  onToggleFavorite(group.provider.id, entry);
                }}
              >
                <Icon name="star" size={14} />
              </button>
            </div>
          {/each}
        {/if}
      </div>
    </div>
  {:else}
    <p class="empty">{t("No results")}</p>
  {/each}
</div>
