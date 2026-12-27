<script lang="ts">
  import { untrack } from "svelte";
  import type { BrowserState } from "../../../../shared/browser";
  import type { BrowserStore } from "../../lib/browser/store.svelte";

  interface Props {
    store: BrowserStore;
    state: BrowserState;
  }

  let { store, state: browser }: Props = $props();

  let input: HTMLInputElement;
  /** The choice the open dialog is for. */
  let asked = "";
  const id = $derived(browser.chooser?.id);

  // The click on the page a moment ago is what lets the dialog open. Without it nothing
  // opens, and the next click on the field asks again.
  $effect(() => {
    if (!id) return;
    untrack(() => {
      asked = id;
      input.multiple = browser.chooser?.multiple ?? false;
      input.accept = browser.chooser?.accept ?? "";
      input.value = "";
      input.click();
    });
  });

  const choose = (files: File[]) => void store.choose(browser.sessionId, asked, files);
</script>

<input
  bind:this={input}
  type="file"
  hidden
  onchange={() => choose(Array.from(input.files ?? []))}
  oncancel={() => choose([])}
/>
