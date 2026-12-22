<script lang="ts">
  import { protocolUrl } from "../lib/remote/state.svelte";
  import { ModuleFrameRequestSchema, type ModuleSurface } from "../../../shared/modules";
  import { requestAgent } from "../lib/desktop";
  import { moduleFrame } from "../lib/modules/frame";
  import { i18n, t } from "../lib/i18n.svelte";
  import type { ModuleHarness } from "../lib/modules/harness";
  import { moduleTransfer } from "../lib/modules/transport";
  import { MODULE_THEME_EVENT, moduleThemeTokens, setModuleStyles } from "../lib/modules/styles";
  import Icon from "./Icon.svelte";

  let { surface, sessionId = "", harness }: { surface: ModuleSurface; sessionId?: string; harness?: ModuleHarness } = $props();
  let frame = $state<HTMLIFrameElement>();
  let html = $state("");
  let error = $state("");
  let retry = $state(0);
  let pending = 0;
  let subscribed = false;
  const moduleName = $derived(surface.module);
  const surfaceId = $derived(surface.id);
  const revision = $derived(surface.revision);
  const placed = $derived(Boolean(surface.placement));

  $effect(() => {
    const name = moduleName;
    const id = surfaceId;
    const version = revision;
    void retry;
    const session = placed ? "" : sessionId;
    let disposed = false;
    html = ""; error = "";
    requestAgent({ type: "modules.surface", ...(session ? { sessionId: session } : {}), name, surface: id, revision: version }).then((response) => {
      if (disposed) return;
      if (!response.ok || typeof response.moduleHtml !== "string") throw new Error(response.error ?? t("Could not load module surface"));
      html = moduleFrame(response.moduleHtml);
    }).catch((cause) => { if (!disposed) error = cause instanceof Error ? cause.message : String(cause); });
    return () => { disposed = true; };
  });

  $effect(() => harness?.subscribe((event) => {
    if (subscribed) frame?.contentWindow?.postMessage({ type: "flecten.module.event", event: moduleTransfer(event) }, "*");
  }));

  $effect(() => {
    frame?.contentWindow?.postMessage({ type: "flecten.module.locale", locale: i18n.locale }, "*");
  });

  async function receive(event: MessageEvent): Promise<void> {
    if (event.source !== frame?.contentWindow) return;
    if (event.data?.type === "flecten.module.ready") { frame?.contentWindow?.postMessage({ type: "flecten.module.initialize", html }, "*"); return; }
    if (event.data?.type === "flecten.module.recover") { window.dispatchEvent(new Event("flecten.module.recover")); return; }
    const parsed = ModuleFrameRequestSchema.safeParse(event.data);
    if (!parsed.success) return;
    if (pending >= 8) {
      frame.contentWindow?.postMessage({ type: "flecten.module.response", id: parsed.data.id, ok: false, error: t("Module request queue is full. Wait for a pending request to finish.") }, "*");
      return;
    }
    const target = frame.contentWindow;
    pending++;
    target?.postMessage({ type: "flecten.module.accepted", id: parsed.data.id }, "*");
    try {
      const request = parsed.data;
      const base = { name: surface.module, surface: surface.id, revision: surface.revision };
      let result: unknown;
      if (request.method === "snapshot" || request.method === "subscribe" || request.method === "request") {
        if (!harness) throw new Error("Harness bridge is unavailable");
        await requestAgent({ type: "modules.authorize", ...(sessionId && sessionId !== "current" ? { sessionId } : {}), ...base, request });
        if (request.method === "snapshot") result = harness.snapshot();
        else if (request.method === "subscribe") { subscribed = true; result = { subscribed: true }; }
        else if (request.command?.type === "interface.styles") { setModuleStyles(surface, request.command.css); result = { applied: true }; }
        else result = await harness.request(request.command);
      } else {
        const response = await requestAgent({ type: "modules.invoke", sessionId: harness?.session() ?? sessionId, ...base, request }, 300_000);
        result = response.moduleResult;
      }
      target?.postMessage({ type: "flecten.module.response", id: request.id, ok: true, result: moduleTransfer(result) }, "*");
    } catch (cause) {
      target?.postMessage({ type: "flecten.module.response", id: parsed.data.id, ok: false, error: cause instanceof Error ? cause.message : String(cause) }, "*");
    } finally { pending--; }
  }
  $effect(() => {
    const update = () => frame?.contentWindow?.postMessage({ type: "flecten.module.theme", tokens: moduleThemeTokens() }, "*");
    window.addEventListener(MODULE_THEME_EVENT, update);
    return () => window.removeEventListener(MODULE_THEME_EVENT, update);
  });
</script>
<svelte:window onmessage={receive} />
<section class="module-surface" aria-label={surface.title}>
  {#if error}
    <div class="module-state">
      <div class="module-message feedback-surface" data-feedback="error">
        <h2 role="alert">{t("Could not load module surface")}</h2>
        <p class="module-name">{surface.title}</p>
        <button class="st-btn" type="button" onclick={() => (retry += 1)}>
          <Icon name="refresh" size={14} /> {t("Retry")}
        </button>
        <details class="feedback-details">
          <summary><Icon name="chevron-right" size={13} />{t("Details")}</summary>
          <pre>{error}</pre>
        </details>
      </div>
    </div>
  {:else if html}
    <iframe bind:this={frame} title={surface.title} sandbox="allow-scripts allow-forms" src={protocolUrl("flecten-summary","module")} referrerpolicy="no-referrer"></iframe>
  {:else}
    <div class="module-state">
      <p class="module-loading" role="status"><Icon name="layers" size={18} />{t("Loading module surface…")}</p>
    </div>
  {/if}
</section>

<style>
  .module-surface {
    flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column;
  }
  iframe { width: 100%; flex: 1; border: 0; min-height: 0; background: var(--bg); }
  .module-state {
    display: grid;
    place-items: safe center;
    flex: 1;
    overflow: auto;
    padding: clamp(12px, 4vi, 28px);
  }
  .module-loading {
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--muted);
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .module-message {
    display: grid;
    justify-items: start;
    gap: 8px;
    width: min(100%, 420px);
    padding: 14px;
    overflow-wrap: anywhere;
  }
  h2 { margin: 0; font-size: 16px; text-wrap: balance; }
  .module-name, pre { margin: 0; color: var(--text-2); font-size: 13px; }
  details { inline-size: 100%; }
  pre { max-block-size: 160px; overflow: auto; white-space: pre-wrap; }
</style>
