<script lang="ts">
  import { overlayPresence } from "../../lib/overlay-presence";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { filterCommands } from "../../lib/composer/commands";
  import type { CommandItem, SkillCommand } from "../../lib/composer/types";
  import { suggestionList } from "../../lib/composer/suggestion-list";
  import "./composer.css";

  interface Props {
    id?: string;
    query: string;
    commands?: readonly SkillCommand[];
    onSelect: (command: CommandItem) => void;
    onClose: () => void;
  }

  let { id = "slash-menu", query, commands = [], onSelect, onClose }: Props = $props();
  const matches = $derived(filterCommands(query, commands).filter(item =>
    !phone.current || item.source !== "builtin" || (item.name !== "terminal" && item.name !== "permissions")));
  let active = $derived.by(() => {
    void matches;
    return 0;
  });
  const labels = $derived({ builtin: t("Commands"), command: t("Custom commands"), skill: t("Skills") });

  function select(index: number) {
    const command = matches[index];
    if (command) onSelect(command);
  }
</script>

<div class="lh-menu lh-slash-menu inline-popover" transition:overlayPresence|global {id}
  role="listbox" aria-label={t("Commands and skills")}
  use:suggestionList={{ count: matches.length, active, onMove: (index) => active = index, onSelect: select, onClose }}
>
  {#each matches as command, index (command.name)}
    {@const selected = index === active}
    {@const hint = selected && query.length > 1 ? command.hint : undefined}
    {#if matches[index - 1]?.source !== command.source && (index > 0 || command.source !== "builtin")}
      <div class="lh-slash-section" aria-hidden="true">{labels[command.source]}</div>
    {/if}
    <button
      class="lh-menu-row lh-slash-row"
      class:is-active={selected}
      class:is-extension={command.source !== "builtin"}
      id={`${id}-option-${index}`}
      type="button"
      role="option"
      aria-selected={selected}
      tabindex="-1"
      data-tooltip={command.source !== "builtin" ? `/${command.name}  ${command.description}` : undefined}
      onmousedown={(event) => event.preventDefault()}
      onpointermove={() => active = index}
      onclick={() => select(index)}
    >
      {#if command.source !== "builtin"}<span class="sr-only">{labels[command.source]}</span>{/if}
      <bdi class="lh-command-name" dir="ltr">/{command.name}</bdi>
      <span class="lh-command-desc">{command.description}</span>
      {#if selected}
        {#if hint}
          <span class="lh-command-hint">{hint}</span>
        {/if}
        <span class="lh-command-enter" aria-hidden="true">↵</span>
      {/if}
    </button>
  {:else}
    <div class="lh-menu-empty" role="status">{t("No match. Try another command.")}</div>
  {/each}
</div>
