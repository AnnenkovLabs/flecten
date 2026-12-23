<script lang="ts">
  import { getContext } from "svelte";
  import { copyText } from "../lib/clipboard.svelte";
  import { quoteInPrompt } from "../lib/composer/quote";
  import { pullGlance, pullNumber } from "../lib/git/pull-address";
  import { type GitStore, gitKey } from "../lib/git/store.svelte";
  import { parseFileReference } from "../lib/file-text";
  import { fileViewer } from "../lib/file-viewer.svelte";
  import { t } from "../lib/i18n.svelte";
  import { openLink } from "../lib/link-tags/open";
  import { selectedText } from "../lib/thread-copy";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";

  /** What every tag of the chat shares: its menu, the glance at a pull request, and quoting. */
  const git = getContext<GitStore | undefined>(gitKey);
  const GLANCE_MS = 300;
  type Target = { kind: "web" | "file"; address: string };

  let menu = $state<{ anchor: HTMLElement; point: { x: number; y: number }; target: Target }>();
  let quote = $state<{ x: number; y: number }>();
  let glance: ReturnType<typeof setTimeout> | undefined;

  function targetOf(element: HTMLElement): Target | null {
    const { kind, path } = element.dataset;
    if (path) return kind === "file" ? { kind, address: path } : kind === "pull-request" ? { kind: "web", address: path } : null;
    const href = element.getAttribute("href") ?? "";
    if (element.matches(".file-chip")) return { kind: "file", address: element.dataset.tooltip ?? href };
    return href.startsWith("https:") || href.startsWith("http:") ? { kind: "web", address: href } : null;
  }

  function tagAt(event: Event): HTMLElement | null {
    if (!(event.target instanceof Element)) return null;
    return event.target.closest<HTMLElement>(".markdown a[href], a.link-tag, .prompt-mention[data-opens]");
  }

  function openMenu(event: MouseEvent): void {
    const anchor = tagAt(event);
    const target = anchor && targetOf(anchor);
    if (event.defaultPrevented || !anchor || !target) return;
    event.preventDefault();
    menu = { anchor, target, point: { x: event.clientX, y: event.clientY } };
  }

  function pick(action: (address: string) => void): void {
    const address = menu?.target.address;
    menu = undefined;
    if (address) action(address);
  }

  function openFile(address: string): void {
    const { path, line } = parseFileReference(address);
    void fileViewer.open(path, line);
  }

  function hover(event: PointerEvent): void {
    clearTimeout(glance);
    const tag = tagAt(event);
    const target = tag && targetOf(tag);
    const number = target?.kind === "web" && git ? pullNumber(git.status, target.address) : null;
    if (!tag || !number) return;
    glance = setTimeout(async () => {
      const pull = await git?.peek(number);
      if (pull) tag.dataset.tooltip = pullGlance(pull);
    }, GLANCE_MS);
  }

  /** The button stands at the end of a passage selected in the chat. */
  function placeQuote(): void {
    const range = document.getSelection()?.rangeCount ? document.getSelection()?.getRangeAt(0) : undefined;
    const owner = range?.commonAncestorContainer;
    const element = owner instanceof Element ? owner : owner?.parentElement;
    if (!range || range.collapsed || !element?.closest(".thread-item")) {
      quote = undefined;
      return;
    }
    const line = [...range.getClientRects()].findLast((rect) => rect.width > 0);
    quote = line && { x: Math.min(line.right, innerWidth - 180), y: line.bottom + 6 };
  }

  function takeQuote(): void {
    const range = document.getSelection()?.getRangeAt(0);
    quote = undefined;
    if (!range) return;
    quoteInPrompt("Selected text in this chat", selectedText(range));
  }
</script>

<svelte:document oncontextmenu={openMenu} onpointerover={hover} onpointerup={() => setTimeout(placeQuote)}
  onkeyup={(event) => { if (event.shiftKey || quote) placeQuote(); }} onscrollcapture={() => (quote = undefined)} />

{#if quote}
  <button class="quote st-btn" type="button" style:left={`${quote.x}px`} style:top={`${quote.y}px`}
    onpointerdown={(event) => event.preventDefault()} onpointerup={(event) => event.stopPropagation()} onclick={takeQuote}>
    <Icon name="chat" size={14} />{t("Quote in message")}
  </button>
{/if}

{#if menu}
  <FloatingMenu role="menu" anchor={menu?.anchor ?? null} point={menu?.point} label={t("Actions")} width={200} preferred="below" onClose={() => (menu = undefined)}>
    <div class="sidebar-action-list">
      {#if menu.target.kind === "web"}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick((href) => openLink(href, true))}><Icon name="arrow-up-right" />{t("Open in browser")}</button>
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(copyText)}><Icon name="copy" />{t("Copy link")}</button>
      {:else}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(openFile)}><Icon name="file" />{t("Open file")}</button>
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(copyText)}><Icon name="copy" />{t("Copy path")}</button>
      {/if}
    </div>
  </FloatingMenu>
{/if}

<style>
  .quote { position: fixed; z-index: 40; gap: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35); }
</style>
