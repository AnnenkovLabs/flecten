<script lang="ts">
  import { tick } from "svelte";
  import type { Computer } from "../../../../shared/computers";
  import { type Weight, WEIGHTS } from "../../lib/computers/choice";
  import { statusWord } from "../../lib/computers/status";
  import { computers } from "../../lib/computers/store.svelte";
  import { canUpdate, computerErrorText, computerHint, loadText, routeName, stepText, viaText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { browser } from "../../lib/remote/state.svelte";
  import { radioKeydown } from "../../lib/settings/navigation";
  import { relativeTime } from "../../lib/ui-polish";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";
  import ComputerPorts from "./ComputerPorts.svelte";
  import "../git/git-menu.css";

  let { computer, focus, onFocused, onOpenFolders }: { computer: Computer; focus: boolean; onFocused: () => void; onOpenFolders: (computer: string) => void } = $props();

  let row: HTMLDivElement;
  let more = $state<HTMLButtonElement>();
  let cancel = $state<HTMLButtonElement>();
  let field = $state<HTMLInputElement>();
  let menu = $state(false);
  let renaming = $state(false);
  let confirming = $state(false);
  let updating = $state(false);
  let draft = $state("");
  let failure = $state("");
  let unfolded = $state(false);
  const id = $props.id();

  const details = $derived([computer.address, computer.version].filter(Boolean).join(", "));
  const via = $derived(viaText(computer));
  const waking = $derived(computers.waking.has(computer.id) && computer.status !== "online");
  const weights: Record<Weight, () => string> = { 2: () => t("Often"), 1: () => t("As usual"), 0: () => t("Never") };
  const hint = $derived(
    computerHint(computer, computers.version, computer.lastSeenAt ? relativeTime(computer.lastSeenAt) : ""),
  );
  const step = $derived(computers.step?.host === computer.address ? computers.step.step : "installing");

  $effect(() => {
    if (!focus) return;
    row.focus();
    onFocused();
  });

  async function run(action: () => Promise<unknown>): Promise<void> {
    failure = "";
    if ((await action()) === undefined)
      failure = computerErrorText(computers.errorCode, computer.name, computers.error);
  }

  function refocus(): void {
    void tick().then(() => more?.focus());
  }

  async function startRename(): Promise<void> {
    menu = false;
    draft = computer.name;
    renaming = true;
    await tick();
    field?.select();
  }

  function rename(event: SubmitEvent): void {
    event.preventDefault();
    const name = draft.trim();
    renaming = false;
    refocus();
    if (name && name !== computer.name) void run(() => computers.rename(computer.id, name));
  }

  function renameKey(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.isComposing) return;
    // Settings would close on the same key.
    event.preventDefault();
    event.stopPropagation();
    renaming = false;
    refocus();
  }

  async function askRemove(): Promise<void> {
    menu = false;
    confirming = true;
    await tick();
    cancel?.focus();
  }

  function retry(): void {
    menu = false;
    refocus();
    void run(() => computers.retry(computer.id));
  }

  async function update(): Promise<void> {
    menu = false;
    refocus();
    updating = true;
    await run(() => computers.update(computer.id));
    updating = false;
  }
</script>

<div class="computer">
  <div class="st-row" tabindex="-1" role="group" aria-label={computer.name} bind:this={row}>
    <div class="st-row-copy">
      {#if renaming}
        <form onsubmit={rename}>
          <input class="st-input" bind:this={field} bind:value={draft} maxlength="80" autocomplete="off" spellcheck="false" aria-label={t("Name")} onkeydown={renameKey} onblur={() => (renaming = false)} />
        </form>
      {:else}
        <span class="st-row-title">{computer.name}</span>
      {/if}
      <span class="st-row-desc">{details}</span>
      {#if via}<span class="st-row-desc">{via}</span>{/if}
    </div>
    <div class="st-row-control">
      {#if confirming}
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" bind:this={cancel} onclick={() => { confirming = false; refocus(); }}>{t("Cancel")}</button>
        <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={() => { confirming = false; void run(() => computers.remove(computer.id)); }}>{t("Remove")}</button>
      {:else}
        <span class="state {computer.status}" role="status"><span class="dot" aria-hidden="true"></span>{statusWord(computer.status)}</span>
        {#if computer.wakeable || waking}
          <button class="st-btn st-btn--sm" type="button" aria-busy={waking || undefined} aria-disabled={waking || undefined} onclick={() => { if (!waking) void computers.wake(computer.id); }}>
            {#if waking}<Spinner />{t("Waking")}{:else}{t("Wake")}{/if}
          </button>
        {/if}
        {#if computer.status === "online"}
          <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => onOpenFolders(computer.id)}>{t("Open a folder")}</button>
        {/if}
        <button class="st-icon-btn fold" type="button" aria-label={t("Details of {0}", [computer.name])} aria-expanded={unfolded} aria-controls={unfolded ? `${id}-details` : undefined} onclick={() => (unfolded = !unfolded)}>
          <Icon name="chevron-down" size={14} />
        </button>
        <button class="st-icon-btn" type="button" bind:this={more} aria-label={t("Actions: {0}", [computer.name])} aria-haspopup="menu" aria-expanded={menu} onclick={() => (menu = !menu)}>
          <Icon name="more" size={16} />
        </button>
      {/if}
    </div>
  </div>
  {#if confirming}
    <p class="st-hint note">{t("Chats and files stay on {0}. This window stops showing them.", [computer.name])}</p>
  {:else if updating}
    <p class="st-hint note busy" role="status"><Spinner />{stepText(step)}</p>
  {:else if hint}
    <p class="st-hint note" role="status">{hint}</p>
  {/if}
  {#if failure}<p class="st-error note" role="alert">{failure}</p>{/if}
  {#if unfolded}
    <div class="details" id={`${id}-details`}>
      {#if computer.routes.length}
        <ul aria-label={t("Ways to reach it")}>
          {#each computer.routes as route (`${route.kind}:${route.address}`)}
            <li class:is-active={route.active}>
              <span>{routeName(route)}</span>
              <span class="address">{route.address}</span>
              {#if route.active}<span class="used"><Icon name="check" size={12} />{t("In use")}</span>{/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if computer.status === "online" && computer.load}<p class="st-hint">{loadText(computer.load)}</p>{/if}
      <div class="weight">
        <span class="st-label" id={`${id}-weight`}>{t("Automatic choice")}</span>
        <div class="style-switch" role="radiogroup" aria-labelledby={`${id}-weight`}>
          {#each WEIGHTS as value (value)}
            {@const checked = (computers.choice.weights[computer.id] ?? 1) === value}
            <button type="button" role="radio" aria-checked={checked} tabindex={checked ? 0 : -1} onclick={() => computers.weigh(computer.id, value)} onkeydown={radioKeydown}>{weights[value]()}</button>
          {/each}
        </div>
      </div>
      <!-- A forward listens on the computer of the daemon, which a browser elsewhere cannot reach. -->
      {#if !browser && computer.status === "online" && computer.features.includes("ports")}
        <ComputerPorts id={computer.id} />
      {/if}
    </div>
  {/if}
</div>

{#if menu && more}
  <FloatingMenu role="menu" anchor={more} label={t("Actions: {0}", [computer.name])} width={228} preferred="below" align="end" onClose={() => (menu = false)}>
    <div class="git-menu">
      <button class="git-row" type="button" role="menuitem" tabindex="-1" onclick={startRename}>
        <Icon name="edit" size={15} />{t("Rename")}
      </button>
      {#if computer.status === "offline"}
        <button class="git-row" type="button" role="menuitem" tabindex="-1" onclick={retry}>
          <Icon name="refresh" size={15} />{t("Connect again")}
        </button>
      {/if}
      {#if canUpdate(computer, computers.version)}
        <button class="git-row" type="button" role="menuitem" tabindex="-1" disabled={updating} onclick={update}>
          <Icon name="download" size={15} />{t("Update Flecten there")}
        </button>
      {/if}
      <!-- Adding over SSH and removing are not for a phone. -->
      {#if !(browser && phone.current)}
        <hr class="git-sep" />
        <button class="git-row" type="button" role="menuitem" tabindex="-1" onclick={askRemove}>
          <Icon name="trash" size={15} />{t("Remove")}
        </button>
      {/if}
    </div>
  </FloatingMenu>
{/if}

<style>
  .st-row { border-radius: calc(8px * var(--round)); }
  form { max-width: 280px; }
  .state { display: inline-flex; align-items: center; gap: 8px; color: var(--text-2); font-size: 12.5px; white-space: nowrap; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--muted); }
  .online .dot { background: var(--success); }
  .connecting .dot, .outdated .dot { background: var(--warning); }
  .offline .dot, .refused .dot { background: var(--error); }
  @media (prefers-reduced-motion: no-preference) { .connecting .dot { animation: pulse 1s ease-in-out infinite alternate; } }
  @keyframes pulse { to { opacity: 0.35; } }
  .note { max-width: 64ch; margin: -8px 0 8px; padding-inline: 12px; line-height: 1.5; text-wrap: pretty; overflow-wrap: anywhere; }
  .busy { display: flex; align-items: center; gap: 8px; }
  .fold[aria-expanded="true"] :global(.icon) { transform: rotate(180deg); }
  .details { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; padding: 2px 12px 12px; }
  .details p { margin: 0; }
  ul { display: grid; gap: 4px; margin: 0; padding: 0; list-style: none; font-size: 12.5px; color: var(--text-2); }
  li { display: flex; flex-wrap: wrap; align-items: center; column-gap: 8px; min-width: 0; }
  li.is-active { color: var(--text); }
  .address { color: var(--muted); overflow-wrap: anywhere; min-width: 0; }
  .used { display: inline-flex; align-items: center; gap: 4px; color: var(--primary); }
  .weight { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
</style>
