<script lang="ts">
  import { DOMSerializer, type Node } from "@tiptap/pm/model";
  import { openExternal } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import "./prompt-editor.css";
  import "./prompt-rich.css";

  /** A sent message drawn exactly as the composer showed it. Built as DOM nodes, never as HTML. */
  let { doc, onImage }: { doc: Node; onImage?: ((path: string) => void) | undefined } = $props();

  function draw(host: HTMLElement) {
    $effect(() => {
      host.replaceChildren(DOMSerializer.fromSchema(doc.type.schema).serializeFragment(doc.content));
      // The empty line left after a list or table was only a place to type.
      while (host.childElementCount > 1 && host.lastElementChild?.matches("p:empty")) host.lastElementChild.remove();
      for (const chip of host.querySelectorAll<HTMLElement>('.prompt-mention[data-kind="image"]')) {
        chip.tabIndex = 0;
        chip.setAttribute("role", "button");
        chip.setAttribute("aria-label", t("Inspect {0}", [chip.textContent ?? ""]));
      }
    });
    const act = (event: Event) => {
      if (!(event.target instanceof Element)) return;
      const link = event.target.closest("a[href]");
      if (link) {
        event.preventDefault();
        void openExternal(link.getAttribute("href") ?? "").catch(() => undefined);
        return;
      }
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
