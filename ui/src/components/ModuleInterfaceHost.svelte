<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ModuleState } from "../../../shared/modules";
  import { requestAgent } from "../lib/desktop";
  import type { ModuleHarness } from "../lib/modules/harness";
  import { ModulePortals } from "../lib/modules/portals";
  import { t } from "../lib/i18n.svelte";
  import { notifyModuleTheme, retainModuleStyles } from "../lib/modules/styles";
  import { toast } from "../lib/toast.svelte";

  let { snapshot, harness }: { snapshot: ModuleState; harness: ModuleHarness } = $props();
  let paused = $state(false);
  let ready = $state(false);
  let portals: ModulePortals | undefined;
  const styles = new Map<string, HTMLStyleElement>();
  let ticket = 0;
  const selected = $derived(snapshot.interfaces.map((item) => `${item.module}:${item.revision}`).join("|"));

  function pause(notify = false): void {
    paused = true;
    try { localStorage.setItem("flecten.interface-paused", "true"); } catch { /* Optional recovery preference. */ }
    if (notify) toast.show(t("Native interface restored. Press Ctrl+Shift+F12 to resume module interfaces."));
  }
  function resume(notify = false): void {
    paused = false;
    try { localStorage.removeItem("flecten.interface-paused"); } catch { /* Optional recovery preference. */ }
    if (notify) toast.show(t("Module interfaces resumed."));
  }
  function toggle(): void {
    if (paused) resume(true);
    else if (snapshot.interfaces.length) pause(true);
  }
  onMount(() => {
    try { paused = localStorage.getItem("flecten.interface-paused") === "true"; } catch { /* Optional recovery preference. */ }
    ready = true;
    const recover = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key === "F12") {
        event.preventDefault();
        if (!event.repeat) toggle();
      }
    };
    window.addEventListener("keydown", recover, true);
    window.addEventListener("flecten.module.recover", toggle);
    return () => { window.removeEventListener("keydown", recover, true); window.removeEventListener("flecten.module.recover", toggle); ticket++; portals?.close(); for (const style of styles.values()) style.remove(); retainModuleStyles(new Set()); };
  });
  $effect(() => {
    if (!ready) return;
    const revision = selected;
    const disabled = paused;
    const current = ++ticket;
    const entries = disabled ? [] : untrack(() => $state.snapshot(snapshot.interfaces));
    const keep = new Set(entries.map((item) => `${item.module}:${item.revision}`));
    retainModuleStyles(keep);
    for (const [key, style] of styles) if (!keep.has(key)) { style.remove(); styles.delete(key); }
    portals?.close(); portals = undefined;
    if (disabled || !entries.length) return;
    Promise.all(entries.map(async (item) => {
      const key = `${item.module}:${item.revision}`;
      if (styles.has(key)) return;
      const response = await requestAgent({ type: "modules.styles", name: item.module, revision: item.revision });
      if (current !== ticket) return;
      const style = document.createElement("style");
      style.dataset.moduleStyle = item.module;
      style.textContent = (response.moduleStyles ?? []).join("\n");
      document.head.append(style); styles.set(key, style);
    })).then(() => {
      if (current !== ticket) return;
      for (const entry of entries) {
        const style = styles.get(`${entry.module}:${entry.revision}`);
        if (style) document.head.append(style);
      }
      notifyModuleTheme();
      const root = document.getElementById("app");
      if (!root) return;
      portals = new ModulePortals(root, harness, (message) => { toast.error(message); });
      portals.update(snapshot.surfaces.filter((s) => s.placement));
    }).catch((cause) => { if (current === ticket) { toast.error(String(cause)); pause(); } });
    // The primitive revision keeps polling and chat updates from recreating custom interfaces.
    void revision;
  });
</script>
