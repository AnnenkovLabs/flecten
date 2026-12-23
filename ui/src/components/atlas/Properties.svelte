<script lang="ts">
  import { tick } from "svelte";
  import type { DocumentBuffer } from "../../lib/atlas/document.svelte";
  import { dateLabel, PAGE_STATUSES, statusLabel } from "../../lib/atlas/labels";
  import { loadBoards, progress } from "../../lib/atlas/progress";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import type { IconName } from "../../lib/types";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import ListProperty from "./ListProperty.svelte";

  type Key = "status" | "due" | "milestone" | "tags" | "sources";
  let {atlas, doc}: {atlas: AtlasStore; doc: DocumentBuffer} = $props();
  const meta = $derived(doc.meta);
  const unique = (values: string[]) => [...new Set(values.filter(Boolean))];
  const milestone = $derived(meta.type === "milestone");
  const milestones = $derived(unique(atlas.milestones.filter(m => m.space === doc.location.space).map(m => m.title)));
  const statuses = $derived(unique([...PAGE_STATUSES, ...atlas.entries(doc.location.space).flatMap(e => e.status ?? []), meta.status ?? ""]));
  const tags = $derived(unique(atlas.entries(doc.location.space).flatMap(e => e.tags ?? [])));
  const chats = $derived(meta.sessions ?? []);
  const names: Record<Key, () => string> = {
    status: () => t("Status"), due: () => t("Due"), milestone: () => t("Milestone"),
    tags: () => t("Tags"), sources: () => t("Source files"),
  };
  const icons: Record<Key, IconName> = {status: "circle", due: "clock", milestone: "star", tags: "asterisk", sources: "file"};
  const keys: Key[] = ["status", "due", "milestone", "tags", "sources"];
  const has = (key: Key) => !!meta[key]?.length;
  let pending = $state<Key>();
  let open = $state<{key: Key; anchor: HTMLElement}>();
  let adding = $state<HTMLElement>();
  const chips: Partial<Record<Key, HTMLElement>> = {};
  const shown = $derived(keys.filter(key => has(key) || pending === key || (milestone && (key === "status" || key === "due"))));
  const unset = $derived(keys.filter(key => !shown.includes(key) && (key !== "milestone" || milestones.length > 0)));

  export function add(anchor: HTMLElement) { adding = anchor; }
  export async function edit(key: Key) {
    adding = undefined;
    pending = key;
    await tick();
    const anchor = chips[key];
    if (anchor) open = {key, anchor};
  }
  function close() { open = undefined; pending = undefined; }
  function set(key: Key, value: string | string[]) { doc.field(key, value); }
  function pick(key: Key, value: string) { set(key, value); close(); }
  function day(offset: number) {
    const date = new Date();
    date.setDate(date.getDate() + offset);
    return [date.getFullYear(), date.getMonth() + 1, date.getDate()].map(n => String(n).padStart(2, "0")).join("-");
  }
  const presets = $derived([[t("Today"), 0], [t("Tomorrow"), 1], [t("In a week"), 7]] as const);
  function chip(node: HTMLElement, key: Key) { chips[key] = node; }

  /** The date on its chip: how far it is when it is within a month, and whether it has passed. */
  const due = $derived.by(() => {
    const date = new Date(`${meta.due}T00:00:00`);
    if (Number.isNaN(date.getTime())) return {text: meta.due ?? "", late: false};
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const days = Math.round((date.getTime() - today.getTime()) / 86_400_000);
    const short = date.toLocaleDateString(i18n.locale, {day: "numeric", month: "short", ...(date.getFullYear() === today.getFullYear() ? {} : {year: "numeric"})});
    const away = new Intl.RelativeTimeFormat(i18n.locale, {numeric: "auto"}).format(days, "day");
    return {text: Math.abs(days) <= 30 ? `${short}, ${away}` : short, late: days < 0 && meta.status !== "done"};
  });

  let count = $state({total: 0, done: 0});
  $effect(() => {
    if (!milestone) return;
    const space = doc.location.space;
    const title = meta.title;
    let active = true;
    void loadBoards(space, atlas.entries(space))
      .then(boards => { if (active) count = progress(boards, title); }).catch(atlas.fail);
    return () => { active = false; };
  });
  const bare = $derived(!shown.length && !chats.length && !(milestone && count.total));
  // The page menu offers the same "add" as the end of the row.
  $effect(() => {
    atlas.chrome.addProperty = doc.review ? undefined : add;
    return () => { atlas.chrome.addProperty = undefined; };
  });
</script>

{#snippet value(key: Key)}
  {@const text = !has(key) ? names[key]() : key === "status" ? statusLabel(meta.status ?? "") : key === "due" ? due.text
    : key === "milestone" ? meta.milestone ?? "" : meta.sources?.length === 1 ? t("1 source file") : t("{0} source files", [meta.sources?.length ?? 0])}
  <button type="button" class="chip" class:empty={!has(key)} class:late={key === "due" && due.late} use:chip={key}
    disabled={!!doc.review} aria-haspopup="dialog" aria-label={has(key) ? `${names[key]()}: ${text}` : names[key]()}
    data-tooltip={key === "sources" && has(key) ? (meta.sources ?? []).join(", ") : key === "due" && has(key) ? `${names[key]()}: ${dateLabel(meta.due ?? "")}` : names[key]()}
    onclick={e => open = {key, anchor: e.currentTarget}}>
    {#if key === "status" && has(key)}<i class="dot is-{meta.status}" aria-hidden="true"></i>
    {:else}<span class="glyph is-{key}" aria-hidden="true"><Icon name={icons[key]} size={14}/></span>{/if}
    <span class="text">{text}</span>
  </button>
{/snippet}

<div class="props" class:bare>
  {#each shown as key (key)}
    {#if key === "tags" && has(key)}
      <span class="tags" use:chip={key}>
        {#each meta.tags ?? [] as tag (tag)}
          <button type="button" class="chip" disabled={!!doc.review} aria-haspopup="dialog" aria-label={`${names[key]()}: ${tag}`}
            data-tooltip={names[key]()} onclick={e => open = {key, anchor: e.currentTarget.parentElement ?? e.currentTarget}}>
            <span class="text">#{tag}</span>
          </button>
        {/each}
      </span>
    {:else}{@render value(key)}{/if}
  {/each}
  {#each chats as id (id)}
    <button type="button" class="chip" data-tooltip={t("Chat")} onclick={() => void atlas.chat.open(id)}>
      <span class="glyph" aria-hidden="true"><Icon name="chat" size={14}/></span>
      <span class="text">{atlas.run.sessions.find(s => s.id === id)?.title || t("Chat")}</span>
    </button>
  {/each}
  {#if milestone && count.total}
    <span class="progress" data-tooltip={t("Progress")}>
      <progress max={count.total} value={count.done} aria-label={t("Progress")}></progress>
      {t("{0} of {1}", [count.done, count.total])}
    </span>
  {/if}
  {#if !doc.review && unset.length}
    <button type="button" class="chip add" aria-haspopup="menu" aria-label={t("Add property")} onclick={e => add(e.currentTarget)}>
      <Icon name="plus" size={13}/>{t("Property")}
    </button>
  {/if}
</div>

{#if adding}
  <FloatingMenu anchor={adding} class="at-menu" role="menu" label={t("Add property")} width={220} preferred="below" onClose={() => adding = undefined}>
    {#each unset as key (key)}
      <button type="button" class="at-item" role="menuitem" tabindex="-1" onclick={() => edit(key)}><Icon name={icons[key]} size={15}/>{names[key]()}</button>
    {:else}<p class="at-meta">{t("All properties are added")}</p>{/each}
  </FloatingMenu>
{/if}
{#if open}
  {@const key = open.key}
  <!-- The menu outlives `open` while it fades out. -->
  <FloatingMenu anchor={open?.anchor ?? null} class="at-menu" label={names[key]()} width={key === "tags" || key === "sources" ? 300 : 240} preferred="below" onClose={close}>
    <div class="editor">
      {#if key === "status"}
        {#each statuses as status (status)}
          <button type="button" class="at-item" aria-pressed={meta.status === status} onclick={() => pick("status", status)}>
            <span class="at-pill is-{status}">{statusLabel(status)}</span>{#if meta.status === status}<small><Icon name="check" size={14}/></small>{/if}
          </button>
        {/each}
      {:else if key === "due"}
        {#each presets as [name, offset]}
          <button type="button" class="at-item" aria-pressed={meta.due === day(offset)} onclick={() => pick("due", day(offset))}>{name}<small>{dateLabel(day(offset))}</small></button>
        {/each}
        <input class="st-input" type="date" aria-label={t("Due")} value={meta.due ?? ""} onchange={e => set("due", e.currentTarget.value)} />
      {:else if key === "milestone"}
        {#each milestones as title (title)}
          <button type="button" class="at-item" aria-pressed={meta.milestone === title} onclick={() => pick("milestone", title)}><Icon name="star" size={15}/>{title}</button>
        {/each}
      {:else if key === "tags"}
        <ListProperty chips addLabel={t("Add tag")} values={meta.tags ?? []} suggestions={tags} limit={40} maxlength={60} onchange={v => set("tags", v)} />
      {:else}
        <ListProperty addLabel={t("Add source")} values={meta.sources ?? []} limit={50} maxlength={400} onchange={v => set("sources", v)} />
      {/if}
      {#if has(key) && key !== "tags" && key !== "sources"}
        <button type="button" class="at-item clear" onclick={() => pick(key, "")}><Icon name="x" size={14}/>{t("Clear")}</button>
      {/if}
    </div>
  </FloatingMenu>
{/if}

<style>
  .props { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-height: 28px; margin-top: 12px; font-size: 13px; line-height: 1.4; }
  /* Nothing to show yet: the offer waits beside the icon, so the text starts right under the title. */
  .bare { position: absolute; inset-block-start: 14px; inset-inline-start: 78px; margin: 0; }
  .tags { display: contents; }
  .chip { display: inline-flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%; min-height: 28px; padding: 0 10px; border-radius: calc(14px * var(--round)); background: color-mix(in srgb, var(--text) 6%, transparent); color: var(--text); transition: background-color 120ms; }
  .chip:hover:not(:disabled) { background: color-mix(in srgb, var(--text) 11%, transparent); }
  .chip:active:not(:disabled) { transform: scale(0.96); }
  .text { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty { color: var(--muted); }
  .glyph { display: grid; flex: none; color: var(--muted); }
  .glyph.is-milestone { color: var(--kind-milestone); }
  .late, .late .glyph { color: var(--warning); }
  .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--text-2); }
  .dot.is-backlog { background: var(--muted); }
  .dot.is-active { background: var(--warning); }
  .dot.is-review { background: var(--flame-need); }
  .dot.is-done { background: var(--atlas); }
  .progress { display: inline-flex; align-items: center; gap: 8px; min-height: 28px; padding: 0 4px; color: var(--text-2); }
  .progress progress { width: 64px; flex: none; }
  .add { gap: 4px; background: none; color: var(--muted); }
  /* Alone in the row, its label starts where the title does. */
  .add:first-child { margin-inline-start: -10px; }
  /* A page without properties offers one only to the person who is up there. */
  :global(.at-page-top:not(:hover, :focus-within)) .bare .add { opacity: 0; }
  .editor { display: flex; flex-direction: column; gap: 2px; min-height: 0; padding: 2px; overflow-y: auto; }
  .clear { color: var(--muted); }
  p { padding: 8px; }
  @media (width < 720px), (pointer: coarse) { .chip { min-height: 44px; border-radius: calc(22px * var(--round)); } }
  @media (pointer: coarse) { :global(.at-page-top) .bare .add { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { .chip { transition: none; } .chip:active:not(:disabled) { transform: none; } }
</style>
