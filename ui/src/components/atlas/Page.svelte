<script lang="ts">
  import { onMount } from "svelte";
  import { addImage, replaceEmpty, retitle, subpage } from "../../lib/atlas/actions";
  import { proposalDiff } from "../../lib/atlas/diff";
  import type { DocumentBuffer } from "../../lib/atlas/document.svelte";
  import { template } from "../../lib/atlas/editor-templates";
  import { splitPage } from "../../lib/atlas/frontmatter";
  import { titleOf } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { trail, UNTITLED } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import { phone } from "../../lib/phone.svelte";
  import DiffFile from "../DiffFile.svelte";
  import Icon from "../Icon.svelte";
  import Outline from "./editor/Outline.svelte";
  import StartWith, { type Start } from "./editor/StartWith.svelte";
  import Toolbar from "./editor/Toolbar.svelte";
  import Heading from "./Heading.svelte";
  import KindIcon from "./KindIcon.svelte";
  import MarkdownEditor from "./MarkdownEditor.svelte";
  import Properties from "./Properties.svelte";

  let {doc, atlas}: {doc: DocumentBuffer; atlas: AtlasStore} = $props();
  const lines = useLines();
  let heading: Heading;
  let properties: Properties;
  let editor = $state<MarkdownEditor>();
  let scroller = $state<HTMLDivElement>();
  const meta = $derived(doc.meta);
  const root = $derived(atlas.trees[doc.location.space]?.root ?? "");
  const proposal = $derived(doc.review ?? doc.proposals[0]);
  const node = $derived(atlas.current === undefined ? undefined : trail(atlas.forest[doc.location.space] ?? [], atlas.current).at(-1));
  const children = $derived(node?.children ?? []);
  const pageOf = (path: string) => atlas.pages.find(p => p.space === doc.location.space && p.path === path);
  const backlinks = $derived(doc.disk.backlinks.map(link => ({link, entry: pageOf(link.path)})));
  const empty = $derived(!doc.page.body.trim());
  // An untouched page can still become something else.
  const choices = $derived(empty && meta.type === "page" && !doc.review && !children.length && !backlinks.length &&
    !meta.status && !meta.due && !meta.tags?.length && !meta.sources?.length && !meta.sessions?.length);
  // Relative images resolve against this; the editor reads it once, when it mounts.
  const file = $derived.by(() => {
    const path = doc.location.path || (atlas.place.dir ? `${atlas.place.dir}/` : "") + `${UNTITLED}.md`;
    return doc.location.space === "project" ? `.atlas/${path}` : `${root}/${path}`;
  });
  function close() { doc.review = undefined; doc.draft = undefined; }
  async function milestone() {
    const title = heading.value();
    if (title && title !== meta.title) await retitle(atlas, title);
    doc.field("type", "milestone");
    await properties.edit("due");
  }
  async function start(kind: Start, name: string) {
    if (kind === "board" || kind === "canvas") return replaceEmpty(atlas, kind, heading.value());
    if (kind === "milestone") return milestone();
    const title = heading.value() || name;
    if (title !== meta.title) await retitle(atlas, title);
    const {text, caret} = template(kind);
    editor?.fill(text, caret);
  }
  onMount(() => {
    if (atlas.intent === "body") editor?.focus?.();
    if (atlas.intent === "due") void properties.edit("due");
    atlas.intent = undefined;
    // The bar above names the page once its title has scrolled away.
    const title = scroller?.querySelector("[data-at-title]");
    const seen = new IntersectionObserver(([entry]) => { atlas.chrome.titleAway = !entry?.isIntersecting; }, {root: scroller ?? null});
    if (title) seen.observe(title);
    return () => { seen.disconnect(); atlas.chrome.titleAway = false; };
  });
</script>

{#snippet row(entry: {kind: "page" | "folder" | "board" | "canvas"; type?: string | undefined; icon?: string | undefined}, title: string, excerpt: string | undefined, open: () => void)}
  <button type="button" class="link" onclick={open}>
    <KindIcon {entry}/>
    <span class="name">{titleOf(title)}</span>
    {#if excerpt}<span class="excerpt">{excerpt}</span>{/if}
  </button>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions (Escape leaves the review from inside it.) -->
<div class="sheet" onkeydown={e => { if (e.key === "Escape" && doc.review) close(); }}>
  <div class="at-scroll" bind:this={scroller}>
    <article class="at-column page">
      {#if proposal}
        <div class="callout suggest">
          <span class="mark" aria-hidden="true"><Icon name="brain" size={18}/></span>
          <span class="words"><strong>{t("The agent suggests a change")}</strong><span>{proposal.summary}</span></span>
          <div class="at-row">
            {#if doc.review}
              <button class="st-btn st-btn--primary" onclick={() => doc.decide(true)}>{t("Accept")}</button>
              {#if doc.draft === undefined}<button class="st-btn" onclick={() => doc.draft = proposal.text}>{t("Edit")}</button>{/if}
              <button class="st-btn" onclick={() => doc.decide(false)}>{t("Decline")}</button>
              <button class="at-icon" aria-label={t("Close")} onclick={close}><Icon name="x" size={15}/></button>
            {:else}
              <button class="st-btn st-btn--primary" onclick={() => doc.review = proposal}>{t("Review")}</button>
            {/if}
          </div>
        </div>
      {:else if doc.disk.outdated.length}
        <div class="callout">
          <span class="mark" aria-hidden="true"><Icon name="clock" size={18}/></span>
          <span class="words" data-tooltip={doc.disk.outdated.join(", ")}><strong>{t("The code changed after this page was written")}</strong></span>
          <button class="st-btn" onclick={() => atlas.chat.begin(doc, root)}>{t("Update with agent")}</button>
        </div>
      {/if}
      <header class="at-page-top">
        <Heading bind:this={heading} icon={meta.icon ?? ""} kind={node?.kind === "folder" ? "folder" : "page"} type={meta.type} title={meta.title === UNTITLED ? "" : meta.title}
          readonly={!!doc.review} autofocus={atlas.intent === "title"}
          onIcon={icon => doc.field("icon", icon)} onTitle={title => void retitle(atlas, title)}
          onEnter={() => editor?.focus?.()} />
        <Properties bind:this={properties} {atlas} {doc} />
      </header>
      <div class="body" class:roomy={!choices && !children.length && !backlinks.length}>
        {#if doc.review && doc.draft === undefined}
          <div class="review"><DiffFile file={proposalDiff(doc.review)} /></div>
        {:else if doc.draft !== undefined}
          <MarkdownEditor {atlas} {file} text={splitPage(doc.draft).body} change={body => doc.draft = splitPage(doc.draft ?? "").header + body} />
        {:else}
          <MarkdownEditor bind:this={editor} main {atlas} {file} text={doc.page.body} change={body => doc.edit(doc.page.header + body)}
            placeholder={t("Write, or press / for blocks")}
            ask={selection => void atlas.chat.begin(doc, root, selection)}
            subpage={title => subpage(atlas, title)}
            picture={image => addImage(atlas, doc, image)}
            {...lines?.list.length ? {share: (text: string, anchor: HTMLElement) => lines.share = {anchor, context: {kind: "page" as const, path: doc.location.path, title: meta.title, text}}} : {}} />
        {/if}
      </div>
      {#if choices}<StartWith pick={(kind, name) => void start(kind, name)} />{/if}
      {#if children.length}
        <nav class="related" aria-label={t("Subpages")}>
          <h2>{t("Subpages")}</h2>
          {#each children as child (child.key)}
            {@render row(child.entry, child.title, child.entry.excerpt, () => void atlas.openNode(child, doc.location.space))}
          {/each}
        </nav>
      {/if}
      {#if backlinks.length}
        <nav class="related" aria-label={t("Linked from")}>
          <h2>{t("Linked from")}</h2>
          {#each backlinks as {link, entry} (link.path)}
            {@render row(entry ?? {kind: "page"}, link.title, entry?.excerpt,
              () => void atlas.open({...link, kind: "page"}, doc.location.space))}
          {/each}
        </nav>
      {/if}
    </article>
  </div>
  {#if atlas.chrome.tools && scroller}
    <div class="outline"><Outline tools={atlas.chrome.tools} {scroller} /></div>
    {#if phone.current}<div class="dock"><Toolbar tools={atlas.chrome.tools} /></div>{/if}
  {/if}
</div>

<style>
  .sheet { position: relative; display: flex; flex: 1; flex-direction: column; min-height: 0; container-type: inline-size; }
  article.at-column.page { padding-top: clamp(16px, 6vh, 56px); }
  .at-page-top { position: relative; }
  .callout { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; margin-bottom: 24px; padding: 12px; border-radius: calc(10px * var(--round)); background: var(--surface); font-size: 13.5px; line-height: 1.45; }
  .suggest { background: color-mix(in srgb, var(--atlas) 14%, var(--bg)); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--atlas) 35%, transparent); }
  .mark { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: calc(8px * var(--round)); color: var(--text-2); background: var(--raised); }
  .suggest .mark { color: var(--accent-text); background: color-mix(in srgb, var(--atlas) 18%, transparent); }
  .words { display: grid; flex: 1 1 200px; min-width: 0; overflow-wrap: anywhere; }
  .words strong { font-weight: 600; color: var(--text); }
  .body { margin-top: 20px; }
  .roomy :global(.editor .cm-content) { min-height: 240px; }
  .related { display: grid; margin-top: 32px; }
  .related h2 { margin: 0 0 4px; font-size: 13px; font-weight: 600; color: var(--muted); }
  .link { display: flex; align-items: center; gap: 8px; min-width: 0; min-height: 34px; margin-inline: -8px; padding: 0 8px; border-radius: calc(8px * var(--round)); text-align: start; font-size: 14.5px; line-height: 1.4; transition: background-color 120ms; }
  .link:hover { background: var(--raised); }
  .name { flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 550; color: var(--text); }
  .excerpt { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; color: var(--muted); }
  .outline { display: none; position: absolute; top: 56px; bottom: 16px; right: 16px; width: 200px; pointer-events: none; }
  .outline :global(nav) { pointer-events: auto; }
  @container (width >= 1120px) { .outline { display: block; } }
  .dock { flex: none; overflow-x: auto; scrollbar-width: none; padding: 4px 8px; border-top: 1px solid var(--line); background: var(--surface); }
  .dock :global(.toolbar) { width: max-content; }
  .review :global(.hunk-lines), .review :global(.dl) { width: auto; }
  .review :global(.dl) { grid-template-columns: 34px 34px 16px minmax(0, 1fr); }
  .review :global(.lt) { white-space: pre-wrap; overflow-wrap: anywhere; }
  @media (width < 720px) { .link { min-height: 44px; } article.at-column.page { padding-top: 16px; } }
  @media (prefers-reduced-motion: reduce) { .link { transition: none; } }
</style>
