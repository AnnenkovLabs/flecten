<script lang="ts">
  import { untrack } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { copyText, COPY_FEEDBACK_MS } from "../lib/clipboard.svelte";
  import { parseFileReference } from "../lib/file-text";
  import { fileViewer } from "../lib/file-viewer.svelte";
  import { openLink } from "../lib/link-tags/open";
  import { openExternal } from "../lib/desktop";
  import { renderMarkdownBlocks, splitCodeBlock } from "../lib/markdown/render";
  import { renderMermaid } from "../lib/markdown/mermaid";
  import {
    parseSummaryDestination,
    type SummaryDestination,
  } from "../lib/markdown/summary-navigation";
  import { themeCss } from "../lib/markdown/theme";

  interface Props {
    text: string;
    streaming?: boolean;
    /** Where short references such as `#12` lead. */
    repository?: { host: string; repo: string } | undefined;
    onNavigate?: ((destination: SummaryDestination) => void) | undefined;
  }

  let { text, streaming = false, repository, onNavigate }: Props = $props();

  const uid = $props.id();
  const blocks = $derived(renderMarkdownBlocks(text, streaming, repository));
  let animateFrom = $state(
    untrack(() => (streaming ? (blocks.length <= 1 ? 0 : blocks.length) : Number.POSITIVE_INFINITY)),
  );
  let wasStreaming = untrack(() => streaming);
  const timers = new Map<HTMLButtonElement, ReturnType<typeof setTimeout>>();
  let root = $state<HTMLDivElement | null>(null);
  let mermaidTimer: ReturnType<typeof setTimeout> | undefined;
  let renderPass = 0;

  $effect(() => {
    if (streaming && !wasStreaming) animateFrom = blocks.length;
    wasStreaming = streaming;
  });

  function copyLabel(button: HTMLButtonElement): string {
    const block = button.closest(".code-block");
    const language = block?.querySelector(".code-lang")?.textContent?.trim();
    return language && language !== "text" ? t("Copy code: {0}", [language]) : t("Copy code");
  }

  function feedback(button: HTMLButtonElement, label: string, text: string): void {
    const timer = timers.get(button);
    if (timer) clearTimeout(timer);
    button.textContent = text;
    button.setAttribute("aria-label", label);
    button.classList.toggle("is-copied", text === t("Copied"));
    timers.set(
      button,
      setTimeout(() => {
        timers.delete(button);
        if (!button.isConnected) return;
        button.textContent = t("Copy");
        button.setAttribute("aria-label", copyLabel(button));
        button.classList.remove("is-copied");
      }, COPY_FEEDBACK_MS),
    );
  }

  async function copyCode(button: HTMLButtonElement): Promise<void> {
    const block = button.closest(".code-block");
    if (!block) return;
    const code =
      block.querySelector<HTMLElement>(".diagram-source code") ??
      block.querySelector<HTMLElement>("pre code");
    const value = code?.textContent ?? "";
    if (!value) {
      feedback(button, t("Nothing to copy"), t("Empty"));
      return;
    }
    if (await copyText(value)) feedback(button, t("Code copied"), t("Copied"));
    else feedback(button, t("Could not copy. Try again."), t("Error"));
  }

  /** Two different files of one name also say the folder they are in. */
  function nameFolders(element: HTMLElement): void {
    const folders = new Map<string, Set<string>>();
    const chips = [...element.querySelectorAll<HTMLElement>("a.file-chip")].map((chip) => {
      const [name = "", folder = ""] = (chip.dataset.tooltip ?? "").split(":", 1)[0]?.split("/").reverse() ?? [];
      folders.set(name, (folders.get(name) ?? new Set()).add(folder));
      return { chip, name, folder };
    });
    for (const { chip, name, folder } of chips) {
      const several = (folders.get(name)?.size ?? 0) > 1 && folder && chip.textContent?.startsWith(name);
      if (several) chip.setAttribute("aria-description", folder);
      else chip.removeAttribute("aria-description");
    }
  }

  function showFailure(node: HTMLElement): void {
    if (node.querySelector(".diagram-error")) return;
    const error = document.createElement("p");
    error.className = "diagram-error";
    error.setAttribute("role", "status");
    error.textContent = t("Could not render the Mermaid diagram. The source code is shown below.");
    node.querySelector(".mermaid-canvas")?.before(error);
  }

  async function renderDiagrams(element: HTMLElement, pass: number): Promise<void> {
    // The block still being written may be half a diagram, which would flash an error.
    const nodes = Array.from(element.querySelectorAll<HTMLElement>(".mermaid-diagram")).filter(
      (node) => !streaming || node.closest(".md-block") !== element.lastElementChild,
    );
    for (const [index, node] of nodes.entries()) {
      const source = node.querySelector(".diagram-source code")?.textContent?.trim();
      const canvas = node.querySelector<HTMLElement>(".mermaid-canvas");
      if (!source || !canvas) continue;
      try {
        const svg = await renderMermaid(source, `flecten-mermaid-${uid}-${pass}-${index}`);
        if (pass !== renderPass || !node.isConnected) return;
        if (!svg) throw new Error("unsafe svg");
        canvas.innerHTML = svg;
        canvas.setAttribute("role", "img");
        canvas.setAttribute("aria-label", t("Mermaid diagram, source code below"));
      } catch {
        if (pass !== renderPass || !node.isConnected) return;
        showFailure(node);
      }
    }
  }

  $effect(() => {
    const id = "flecten-markdown-theme";
    if (document.getElementById(id)) return;
    const style = document.createElement("style");
    style.id = id;
    style.textContent = themeCss;
    document.head.append(style);
  });

  $effect(() => {
    const element = root;
    if (!element) return;
    const onClick = (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const button = target.closest("button.code-copy");
      if (button instanceof HTMLButtonElement && element.contains(button)) {
        event.preventDefault();
        void copyCode(button);
        return;
      }
      const link = target.closest("a[href]");
      if (!(link instanceof HTMLAnchorElement) || !element.contains(link)) return;
      const href = link.getAttribute("href")?.trim() ?? "";
      const lower = href.toLowerCase();
      if (!href || href.startsWith("#")) return;
      event.preventDefault();
      if (lower.startsWith("mailto:") || lower.startsWith("tel:")) {
        void openExternal(href).catch(() => undefined);
        return;
      }
      if (lower.startsWith("flecten://")) {
        const destination = parseSummaryDestination(href);
        if (destination) {
          if (destination.kind === "file") {
            void fileViewer.open(destination.path, destination.line);
          } else {
            onNavigate?.(destination);
          }
        }
        return;
      }
      if (lower.startsWith("http://") || lower.startsWith("https://")) {
        openLink(href, event.ctrlKey || event.metaKey);
        return;
      }
      const ref = parseFileReference(href);
      if (ref.path) void fileViewer.open(ref.path, ref.line);
    };
    element.addEventListener("click", onClick);
    return () => element.removeEventListener("click", onClick);
  });

  $effect(() => {
    void blocks;
    if (root) nameFolders(root);
  });

  $effect(() => {
    const element = root;
    void blocks;
    if (!element) return;
    renderPass += 1;
    const pass = renderPass;
    clearTimeout(mermaidTimer);
    if (!element.querySelector(".mermaid-diagram")) return;
    mermaidTimer = setTimeout(() => {
      void renderDiagrams(element, pass);
    }, 250);
    return () => clearTimeout(mermaidTimer);
  });

  $effect(() => {
    return () => {
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
    };
  });
</script>

<div class="markdown" bind:this={root}>
  {#each blocks as html, index (index)}
    {@const code = splitCodeBlock(html)}
    <!-- Each block takes its own direction, so Arabic and Hebrew read right to left. -->
    <div class="md-block" class:is-entering={index >= animateFrom} dir="auto">
      {#if code}<div class="code-block">{@html code.head}{@html code.body}</div>{:else}{@html html}{/if}
    </div>
  {/each}
</div>
