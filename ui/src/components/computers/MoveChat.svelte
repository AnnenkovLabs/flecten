<script lang="ts">
  import { onMount, tick } from "svelte";
  import { type MoveErrorCode, MoveErrorCodeSchema, type MoveLook } from "../../../../shared/moves";
  import { call, type MoveFrom } from "../../lib/computers/api";
  import { moves } from "../../lib/computers/moves.svelte";
  import { computers } from "../../lib/computers/store.svelte";
  import { bestTarget, moveTargets, type Target } from "../../lib/computers/targets";
  import { moveErrorText, travelText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import { formatModelName } from "../../lib/model-name";
  import Select from "../controls/Select.svelte";
  import Dialog from "../Dialog.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";

  let { sessionId, from, title, choose, onClose }: {
    sessionId: string;
    /** Where the chat is now. */
    from: MoveFrom;
    title?: string;
    /** The computer chosen beforehand. */
    choose?: { location?: string | undefined };
    onClose: () => void;
  } = $props();

  const SHOWN = 5;
  const id = $props.id();
  const key = (location: string | undefined) => location ?? "";
  let form = $state<HTMLFormElement>();
  let look = $state.raw<MoveLook>();
  let failure = $state("");
  let starting = $state(false);
  let picked = $state<string>();
  let folders = $state<Record<string, string>>({});
  let include = $state<string[]>([]);
  let all = $state(false);

  const targets = $derived(look ? moveTargets(from, sessionId, look.repository) : []);
  const target = $derived(targets.find((item) => key(item.location) === picked && item.state === "ready"));
  const name = $derived(target?.name ?? "");
  const cwd = $derived(target && (folders[key(target.location)] ?? target.folders[0]?.cwd));
  const problems = $derived(look?.problems ?? []);
  const missing = $derived(
    look?.model && target?.computer?.models && !target.computer.models.includes(look.model) ? look.model : "",
  );

  // Also after the chosen computer went away, or the only one woke up.
  $effect(() => {
    if (!look || target) return;
    const wanted = choose && targets.find((item) => item.location === choose.location && item.state === "ready");
    const next = wanted ?? bestTarget(targets, look.model);
    if (!next) return;
    picked = key(next.location);
    void tick().then(() => form?.querySelector<HTMLInputElement>("input:checked")?.focus());
  });

  function reason(error: unknown, on: string): string {
    const event = error instanceof Error ? error.cause : undefined;
    const code = MoveErrorCodeSchema.safeParse(
      event && typeof event === "object" && "code" in event ? event.code : undefined,
    ).data;
    return code ? moveErrorText(code, on) : error instanceof Error ? error.message : String(error);
  }

  onMount(async () => {
    try {
      look = (await call("computers.move.look", { from, sessionId })).look;
    } catch (error) {
      failure = reason(error, computers.find(from.location)?.name ?? t("This computer"));
    }
  });

  function note(item: Target): string {
    if (item.state === "offline") return t("Offline");
    if (item.state === "connecting") return t("Connecting");
    if (item.state === "old") return t("Flecten there is too old for this.");
    const folder = item.folders.find((entry) => entry.cwd === folders[key(item.location)]) ?? item.folders[0];
    if (!item.location) return folder ? t("The folder {0} here.", [folder.name]) : t("A new folder will be made here.");
    return folder ? t("The folder {0} there.", [folder.name]) : t("A new folder will be made there.");
  }

  /** The other computer of a problem: the one without the space, or the one the chat is on. */
  const about = (code: MoveErrorCode) =>
    code === "offline" ? (computers.find(from.location)?.name ?? name) : name;

  async function start(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!target || problems.length || starting) return;
    starting = true;
    failure = "";
    try {
      await moves.start({ from, sessionId, to: { location: target.location, ...(cwd ? { cwd } : {}) }, include });
      onClose();
    } catch (error) {
      failure = reason(error, name);
      starting = false;
    }
  }
</script>

<Dialog title={t("Continue on another computer")} description={title || look?.title || ""} onDismiss={onClose}>
  {#if !look}
    {#if !failure}<p class="note busy" role="status"><Spinner />{t("Checking what would move")}</p>{/if}
  {:else}
    <form id={`${id}-form`} bind:this={form} onsubmit={start}>
      <div class="targets" role="radiogroup" aria-label={t("Computer")}>
        {#each targets as item (key(item.location))}
          {@const chosen = target?.location === item.location && Boolean(target)}
          {@const waking = item.location && computers.waking.has(item.location) && item.state !== "ready"}
          <div class="target" class:is-chosen={chosen}>
            <label class:is-off={item.state !== "ready"}>
              <input type="radio" name={`${id}-target`} checked={chosen} disabled={item.state !== "ready"}
                onchange={() => (picked = key(item.location))} />
              <Icon name={item.location ? "computer" : "desktop"} size={15} />
              <span class="copy">
                <span>{item.name}</span>
                <span class="note">{note(item)}</span>
              </span>
              {#if chosen}<Icon name="check" size={13} />{/if}
            </label>
            {#if item.computer && (item.computer.wakeable || waking)}
              <button class="st-btn st-btn--sm" type="button" aria-label={t("Wake {0}", [item.name])} aria-busy={waking || undefined} aria-disabled={waking || undefined}
                onclick={() => { if (!waking && item.location) void computers.wake(item.location); }}>
                {#if waking}<Spinner />{t("Waking")}{:else}{t("Wake")}{/if}
              </button>
            {/if}
          </div>
        {/each}
      </div>
    </form>
    {#if target && target.folders.length > 1}
      <div class="folder">
        <span class="note" id={`${id}-folder`}>{t("Folder on {0}", [name])}</span>
        <Select class="st-select" aria-labelledby={`${id}-folder`} value={cwd}
          options={target.folders.map((folder) => ({ value: folder.cwd, label: folder.name, detail: folder.cwd }))}
          onchange={(value) => { if (value) folders[key(target.location)] = value; }} />
      </div>
    {/if}
    {#if problems.length}
      <div role="alert">
        {#each problems as code (code)}<p class="st-error">{moveErrorText(code, about(code))}</p>{/each}
      </div>
    {:else}
      <p class="note">{travelText(look)}</p>
      {#if look.ignored.length}
        <div class="ignored" role="group" aria-labelledby={`${id}-ignored`}>
          <p class="note" id={`${id}-ignored`}>{t("Git ignores these files, so they stay here unless you take them along")}</p>
          {#each all ? look.ignored : look.ignored.slice(0, SHOWN) as file (file)}
            <label class="file"><input type="checkbox" value={file} bind:group={include} /><span>{file}</span></label>
          {/each}
          {#if !all && look.ignored.length > SHOWN}
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (all = true)}>{t("Show all")}</button>
          {/if}
        </div>
      {/if}
    {/if}
    {#if missing}
      <p class="note" role="status">{t("{0} is not connected on {1}. You can choose another model there.", [formatModelName(missing.slice(missing.indexOf("/") + 1)), name])}</p>
    {/if}
  {/if}
  {#if failure}<p class="st-error" role="alert">{failure}</p>{/if}
  {#snippet actions()}
    <button class="st-btn st-btn--quiet" type="button" onclick={onClose}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="submit" form={`${id}-form`} aria-busy={starting || undefined}
      disabled={!target || problems.length > 0 || starting}>
      {#if starting}<Spinner />{/if}{t("Move")}
    </button>
  {/snippet}
</Dialog>

<style>
  .targets { display: grid; gap: 1px; }
  .target { display: flex; align-items: center; gap: 8px; min-width: 0; padding-inline-end: 8px; border-radius: calc(7px * var(--round)); }
  .target.is-chosen { background: var(--raised); }
  .target > label { display: flex; flex: 1; align-items: center; gap: 10px; min-width: 0; min-height: max(32px, var(--control-h)); padding: 6px 8px; cursor: pointer; }
  .target > label.is-off { color: var(--muted); cursor: default; }
  .target:has(input:focus-visible) { outline: 2px solid var(--primary); outline-offset: -2px; }
  .target input { position: absolute; width: 1px; height: 1px; opacity: 0; }
  .copy { display: flex; flex: 1; flex-direction: column; min-width: 0; font-size: 13px; font-weight: 500; line-height: 1.4; overflow-wrap: anywhere; }
  .note { margin: 0; color: var(--muted); font-size: 12px; font-weight: 400; line-height: 1.5; text-wrap: pretty; overflow-wrap: anywhere; }
  .folder { display: grid; gap: 4px; min-width: 0; }
  .ignored { display: grid; justify-items: start; gap: 6px; min-width: 0; }
  .file { display: flex; align-items: center; gap: 8px; min-width: 0; font-family: var(--mono); font-size: 12px; overflow-wrap: anywhere; cursor: pointer; }
  .file input { flex: none; accent-color: var(--primary); }
  .busy { display: flex; align-items: center; gap: 8px; }
  form { min-width: 0; }
</style>
