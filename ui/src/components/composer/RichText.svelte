<script lang="ts">
  import { DOMSerializer, type Node } from "@tiptap/pm/model";
  import { Transform } from "@tiptap/pm/transform";
  import { tagAddresses } from "../../lib/composer/prompt-links";
  import type { CommandTag } from "../../lib/composer/command-tag";
  import { openLink, openTag } from "../../lib/link-tags/open";
  import { t } from "../../lib/i18n.svelte";
  import "./prompt-editor.css";
  import "./prompt-rich.css";

  /** A sent message drawn exactly as the composer showed it. Built as DOM nodes, never as HTML. */
  let { doc, command, onImage }: { doc: Node; command?: CommandTag | null; onImage?: ((path: string) => void) | undefined } = $props();

  function draw(host: HTMLElement) {
    $effect(() => {
      const shown = new Transform(doc);
      tagAddresses(shown, { from: 0, to: doc.content.size });
      host.replaceChildren(DOMSerializer.fromSchema(doc.type.schema).serializeFragment(shown.doc.content));
      const first = host.firstChild?.firstChild;
      if (command && first instanceof Text) {
        const tag = document.createElement("span");
        tag.className = command.class;
        first.splitText(command.length);
        first.replaceWith(tag);
        tag.append(first);
      }
      // The empty line left after a list or table was only a place to type.
      while (host.childElementCount > 1 && host.lastElementChild?.matches("p:empty")) host.lastElementChild.remove();
      for (const chip of host.querySelectorAll<HTMLElement>('.prompt-mention[data-opens]')) {
        chip.tabIndex = 0;
        chip.setAttribute("role", "button");
        if (chip.dataset.kind === "image") chip.setAttribute("aria-label", t("Inspect {0}", [chip.textContent ?? ""]));
      }
    });
    const act = (event: MouseEvent | KeyboardEvent) => {
      if (!(event.target instanceof Element)) return;
      const browser = event.ctrlKey || event.metaKey;
      const link = event.target.closest("a[href]");
      if (link) {
        event.preventDefault();
        openLink(link.getAttribute("href") ?? "", browser);
        return;
      }
      if (openTag(event.target, browser)) return;
      const path = event.target.closest<HTMLElement>('.prompt-mention[data-kind="image"]')?.dataset.path;
      if (path) onImage?.(path);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      if (!(event.target instanceof HTMLElement) || !event.target.matches(".prompt-mention")) return;
      event.preventDefault();
      act(event);
    };
    host.addEventListener("click", act);
    host.addEventListener("keydown", key);
    return {
      destroy() {
        host.removeEventListener("click", act);
        host.removeEventListener("keydown", key);
      },
    };
  }
</script>

<div class="prompt-rich" use:draw></div>
