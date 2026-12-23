<script lang="ts">
  import { getContext } from "svelte";
  import { carryComposerText, clearComposerDraft, composerDrafts } from "../../lib/composer/drafts.svelte";
  import { automaticSpot, chatSpots, type Spot } from "../../lib/computers/places";
  import { computers } from "../../lib/computers/store.svelte";
  import { freeText } from "../../lib/computers/texts";
  import { onAgentEvent } from "../../lib/desktop";
  import { type GitStore, gitKey } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { NewSessionProject } from "../../lib/new-session";
  import { type Place, placeKey } from "../../lib/place";
  import { toast } from "../../lib/toast.svelte";
  import BranchMenu from "../git/BranchMenu.svelte";
  import Spinner from "../git/Spinner.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import "../git/git-menu.css";

  let { project, model, onSwitch, onSelectTask }: {
    project: NewSessionProject;
    model: string;
    onSwitch: (place: Place) => void | Promise<void>;
    onSelectTask: (id: string) => void;
  } = $props();

  const git = getContext<GitStore | undefined>(gitKey);
  let open = $state<"place" | "branches" | null>(null);
  let trigger = $state<HTMLButtonElement>();

  const here = $derived({ path: project.path ?? "", name: project.name, location: project.location });
  const remote = $derived(git?.status?.remote);
  const spots = $derived(chatSpots(here, remote ? `${remote.host}/${remote.repo}`.toLowerCase() : null));
  const automatic = $derived(automaticSpot(spots, model));
  const chosen = $derived(computers.choice.on ? automatic : undefined);

  function pick(spot: Spot): void {
    // Picking a computer by hand means it.
    if (computers.choice.on) computers.choose({ on: false });
    void move(spot);
  }

  async function move(spot: Spot): Promise<void> {
    open = null;
    trigger?.focus({ preventScroll: true });
    if (spot.current) return;
    const from = composerDrafts.task;
    const hadFiles = !!composerDrafts.attachments[from]?.length;
    await onSwitch({ path: spot.path, location: spot.location });
    // The switch can be refused, for example by unsaved files; then the draft stays.
    if (composerDrafts.task === from) return;
    carryComposerText(from);
    if (hadFiles) toast.show(t("Attachments stay on this computer."));
  }

  /** Resolves when the workspace of the spot answered, false after a while without it. */
  function answered(spot: Spot): Promise<boolean> {
    const key = placeKey(spot.path, spot.location);
    return new Promise((resolve) => {
      const done = (ready: boolean) => {
        clearTimeout(timer);
        stop();
        resolve(ready);
      };
      const timer = setTimeout(() => done(false), 20_000);
      const stop = onAgentEvent((event) => {
        if (event.type === "status" && placeKey(event.cwd, event.location) === key) done(true);
      });
    });
  }

  let sending = false;
  /** Carries a new message to the chosen computer and sends it there. */
  async function sendThere<A extends unknown[]>(spot: Spot, args: A, send: (...args: A) => unknown) {
    const from = composerDrafts.task;
    const text = composerDrafts.values[from];
    const ready = answered(spot);
    await move(spot);
    // A refused switch leaves the draft where it was.
    if (composerDrafts.task === from || !(await ready)) return;
    // Otherwise the last chat of that folder would open over the new one.
    onSelectTask("current");
    if (send(...args) === false) return;
    // Sending gave the draft to the new chat.
    if (composerDrafts.values[composerDrafts.task] === text) clearComposerDraft(composerDrafts.task);
  }

  $effect(() => {
    computers.route = <A extends unknown[], R>(args: A, send: (...args: A) => R): R | boolean => {
      if (sending) return false;
      const spot = computers.choice.on ? automaticSpot(spots, model)?.spot : undefined;
      // Attached files and pages are of this computer, so the message stays with them.
      const [, , ...extras] = args;
      const attached =
        Boolean(composerDrafts.attachments[composerDrafts.task]?.length) ||
        extras.slice(0, 3).some((extra) => Array.isArray(extra) && extra.length > 0);
      if (!spot || spot.current || attached) return send(...args);
      sending = true;
      void sendThere(spot, args, send).finally(() => (sending = false));
      return false;
    };
    return () => (computers.route = undefined);
  });

  const choices = [
    { isolated: false, label: () => t("Current folder"), note: () => t("Work straight in the project folder.") },
    {
      isolated: true,
      label: () => t("Its own copy"),
      note: () => t("A separate worktree, so several chats stay out of each other's way."),
    },
  ];

  function choose(isolated: boolean): void {
    if (git) git.isolated = isolated;
    open = null;
    trigger?.focus({ preventScroll: true });
  }
</script>

{#if git?.status?.repository}
  <button
    class="ns-workplace"
    type="button"
    bind:this={trigger}
    aria-haspopup="menu"
    aria-expanded={open !== null}
    disabled={git.preparing}
    onclick={() => (open = open ? null : "place")}
  >
    {#if git.preparing}
      <Spinner />
      <span role="status">{t("Preparing the copy")}</span>
    {:else}
      <Icon name={git.isolated ? "folder-git" : "branch"} size={14} />
      <span class="ns-workplace-name">{git.status.branch ?? t("No branch")}</span>
      {#if git.isolated}<span class="ns-workplace-note">{t("Its own copy")}</span>{/if}
      {#if chosen}<span class="ns-workplace-note">{freeText(chosen.spot.label, chosen.free)}</span>{/if}
      <Icon name="chevron-down" size={12} />
    {/if}
  </button>

  {#if trigger && open === "place"}
    <FloatingMenu role="menu" anchor={trigger} label={t("Where this chat works")} width={300} preferred="below" onClose={() => (open = null)}>
      <div class="git-menu">
        {#if spots.length}
          {#if automatic}
            <button class="git-row" type="button" role="menuitemcheckbox" tabindex="-1" aria-checked={computers.choice.on}
              onclick={() => { computers.choose({ on: !computers.choice.on }); open = null; trigger?.focus({ preventScroll: true }); }}>
              <Icon name="spark" size={15} />
              <span class="git-row-text">
                <span>{t("Let Flecten choose")}</span>
                <span class="git-row-note">{t("The computer with the most free power.")}</span>
              </span>
              {#if computers.choice.on}<Icon name="check" size={13} />{/if}
            </button>
          {/if}
          {#each spots as spot (`${spot.location ?? ""}:${spot.path}`)}
            <button class="git-row" type="button" role="menuitem" tabindex="-1" aria-current={spot.current && !chosen ? "true" : undefined} onclick={() => pick(spot)}>
              <Icon name={spot.location ? "computer" : "desktop"} size={15} />
              <span class="git-row-text">
                <span>{spot.label}</span>
                {#if !spot.current}<span class="git-row-note">{t("The folder {0} there.", [spot.folder])}</span>{/if}
              </span>
              {#if spot.current && !chosen}<Icon name="check" size={13} />{/if}
            </button>
          {/each}
          <hr class="git-sep" />
        {/if}
        {#each choices as choice (choice.isolated)}
          <button
            class="git-row"
            type="button"
            role="menuitem"
            tabindex="-1"
            aria-current={git.isolated === choice.isolated ? "true" : undefined}
            onclick={() => choose(choice.isolated)}
          >
            <Icon name={choice.isolated ? "folder-git" : "folder"} size={15} />
            <span class="git-row-text">
              <span>{choice.label()}</span>
              <span class="git-row-note">{choice.note()}</span>
            </span>
            {#if git.isolated === choice.isolated}<Icon name="check" size={13} />{/if}
          </button>
        {/each}
        <hr class="git-sep" />
        <button class="git-row" type="button" role="menuitem" tabindex="-1" onclick={() => (open = "branches")}>
          <Icon name="branch" size={15} />
          <span class="git-row-text">{t("Switch branch…")}</span>
        </button>
      </div>
    </FloatingMenu>
  {:else if trigger && open === "branches"}
    <BranchMenu {git} anchor={trigger} onClose={() => (open = null)} />
  {/if}
{/if}
