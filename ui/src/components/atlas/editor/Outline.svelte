<script lang="ts">
  import { type Heading, headings } from "../../../lib/atlas/editor-headings";
  import type { EditorTools } from "../../../lib/atlas/editor-chrome.svelte";
  import { t } from "../../../lib/i18n.svelte";

  let { tools, scroller }: { tools: EditorTools; scroller: HTMLElement } = $props();
  const list = $derived(headings(tools.state));
  const top = $derived(Math.min(...list.map((h) => h.level)));
  let current = $state(0);
  /** Where a heading is on screen, measured from the top of the scrolling page. */
  const offset = (heading: Heading) =>
    tools.view.documentTop + tools.view.lineBlockAt(heading.from).top - scroller.getBoundingClientRect().top;

  function measure() {
    let next = 0;
    list.forEach((heading, index) => { if (offset(heading) <= 120) next = index; });
    if (scroller.scrollTop && scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2)
      next = list.length - 1;
    current = next;
  }
  function go(heading: Heading) {
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    scroller.scrollBy({ top: offset(heading) - 32, behavior: reduced ? "auto" : "smooth" });
  }
  $effect(() => {
    scroller.addEventListener("scroll", measure, { passive: true });
    measure();
    return () => scroller.removeEventListener("scroll", measure);
  });
</script>

{#if list.length > 1}
  <nav aria-label={t("Contents")}>
    {#each list as heading, index (heading.from)}
      <button type="button" style:padding-inline-start={`${10 + (heading.level - top) * 12}px`}
        aria-current={index === current ? "true" : undefined} onclick={() => go(heading)}>{heading.text}</button>
    {/each}
  </nav>
{/if}

<style>
  nav { display: grid; align-content: start; max-height: 100%; overflow-y: auto; }
  button {
    position: relative; min-height: 28px; padding: 4px 8px 4px 10px; overflow: hidden; text-align: start; text-overflow: ellipsis;
    white-space: nowrap; font-size: 12.5px; line-height: 1.4; color: var(--muted); transition: color 120ms;
  }
  button::before { content: ""; position: absolute; left: 0; top: 7px; bottom: 7px; width: 2px; border-radius: 2px; }
  button:hover { color: var(--text-2); }
  button[aria-current] { color: var(--text); }
  button[aria-current]::before { background: var(--primary); }
</style>
