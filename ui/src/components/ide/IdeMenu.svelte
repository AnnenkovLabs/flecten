<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { ideCommands, type CommandId } from "../../lib/ide/commands";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import "./ide-menus.css";

  let { onExecute }: { onExecute: (id: CommandId) => void } = $props();
  const commands = $derived(ideCommands());
  const groups = $derived([...new Set(commands.map((command) => command.group))]);
  let nav: HTMLElement;
  let current = $state<{ anchor: HTMLButtonElement; group: string; focus: "first" | "last" } | null>(null);

  function open(anchor: HTMLButtonElement, group: string, last = false): void {
    current = { anchor, group, focus: last ? "last" : "first" };
  }

  function move(event: KeyboardEvent, group: string): void {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const index = (groups.indexOf(group) + delta + groups.length) % groups.length;
    const button = nav.querySelectorAll<HTMLButtonElement>("[aria-haspopup]")[index];
    const name = groups[index];
    if (!button || !name) return;
    button.focus({ preventScroll: true });
    if (current) open(button, name);
  }

  function execute(id: CommandId): void {
    current?.anchor.focus({ preventScroll: true });
    current = null;
    onExecute(id);
  }
</script>

<nav bind:this={nav} class="ide-menu" aria-label={t("IDE menu")}>
  {#each groups as name (name)}
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={current?.group === name}
      onclick={(event) => current?.group === name ? current = null : open(event.currentTarget, name)}
      onkeydown={(event) => {
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          open(event.currentTarget, name, event.key === "ArrowUp");
        } else move(event, name);
      }}
    >{name}</button>
  {/each}
  <button class="compact-menu" type="button" aria-label={t("IDE command menu")} data-tooltip={t("Command palette")} onclick={() => onExecute("palette")}><Icon name="more" size={16} /></button>
</nav>
{#if current}
  {#each [current] as active (active.group)}
    <FloatingMenu class="ide-menu-popover ide-action-menu" role="menu" anchor={active.anchor}
      menuFocus={active.focus} preferred="below" width={320} maxHeight={540} label={active.group}
      onClose={() => { if (current === active) current = null; }}>
      {#each commands.filter((command) => command.group === active.group) as command (command.id)}
        <button role="menuitem" tabindex="-1" type="button"
          onkeydown={(event) => move(event, command.group)}
          onclick={() => execute(command.id)}>
          <span>{command.label}</span>{#if command.shortcut}<kbd>{command.shortcut}</kbd>{/if}
        </button>
      {/each}
    </FloatingMenu>
  {/each}
{/if}
<style>
  nav { display: flex; align-items: center; gap: 2px; min-width: 0; }
  nav > button { min-height: 28px; padding-inline: 8px; font-size: 12px; border-radius: 4px; color: var(--text-2); white-space: nowrap; }
  nav > button:is(:hover, [aria-expanded="true"]) { background: var(--raised); color: var(--text); }
  .compact-menu { display: none; }
  @container ide-editor (max-width: 900px) {
    nav > button { display: none; }
    nav > .compact-menu { display: grid; place-items: center; }
  }
</style>
