<script lang="ts">
  import { tick, untrack } from "svelte";
  import { openExternal } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { safeUrl } from "../../lib/mcp/app-values";
  import { elicitationContent, elicitationFields } from "../../lib/settings/elicitation";
  import { elicitationPlace } from "../../lib/settings/elicitation-place.svelte";
  import type { ElicitationRequest } from "../../lib/settings/extension-types";
  import { extensions } from "../../lib/settings/extensions.svelte";
  import Icon from "../Icon.svelte";
  import ElicitationForm from "./ElicitationForm.svelte";
  import ServerLogo from "./ServerLogo.svelte";

  interface Props {
    request: ElicitationRequest;
    total: number;
  }
  let { request, total }: Props = $props();

  const server = $derived(extensions.mcp?.servers.find((entry) => entry.id === request.server));
  const name = $derived(server?.name ?? request.server);
  const fields = $derived(elicitationFields(request));
  // The card is keyed by request, so its draft is taken once.
  const values = untrack(() => elicitationPlace.draft(request));
  let errors = $state<Record<string, string>>({});
  let sending = $state(false);
  let opened = $state(false);
  let problem = $state("");
  let root = $state<HTMLElement>();
  const url = $derived(request.mode === "url" && request.url ? safeUrl(request.url) : undefined);
  const disguised = $derived(url?.hostname.split(".").some((part) => part.startsWith("xn--")) === true);
  const authorization = $derived(extensions.mcp?.authorizations.find((entry) => entry.server === request.server));
  const unsupported = $derived(fields.some((field) => field.type === "unsupported"));
  const title = $derived(
    request.mode === "url"
      ? t("{0} asks you to open a page", [name])
      : request.mode === "sign_in"
        ? t("{0} needs you to sign in to continue", [name])
        : name,
  );

  async function answer(action: "accept" | "decline" | "cancel", content?: Record<string, never>): Promise<void> {
    if (sending) return;
    sending = true;
    await extensions.answer(request.id, action, content);
    sending = false;
  }

  async function send(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const result = elicitationContent(fields, $state.snapshot(values));
    errors = "error" in result ? result.error : {};
    if ("content" in result) return answer("accept", result.content as Record<string, never>);
    await tick();
    root?.querySelector<HTMLElement>(`[data-field="${CSS.escape(Object.keys(errors)[0] ?? "")}"] :is(input, button)`)?.focus();
  }

  async function openPage(): Promise<void> {
    if (!url) return;
    problem = "";
    try {
      await openExternal(url.href);
      opened = true;
    } catch (error) {
      problem = error instanceof Error ? error.message : String(error);
    }
  }

  async function signIn(): Promise<void> {
    opened = true;
    await extensions.authorize(request.server);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    event.preventDefault();
    void answer("cancel");
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="e-card" aria-label={t("Request from server {0}", [name])} bind:this={root} {onkeydown}>
  <header class="e-head">
    <ServerLogo id={request.server} address={server?.target} src={server?.icon} size={16} />
    <strong>{title}</strong>
    {#if total > 1}<span class="count">{t("{0} of {1}", [1, total])}</span>{/if}
    <button class="st-icon-btn e-close" type="button" aria-label={t("Close")} disabled={sending} onclick={() => answer("cancel")}>
      <Icon name="x" size={14} />
    </button>
  </header>
  <p class="message" role="status">{request.message}</p>

  {#if request.mode === "url"}
    {#if url}
      <p class="host">{url.host}</p>
      <p class="address">{url.href}</p>
      {#if disguised}<p class="st-error">{t("This address uses special characters that can imitate another site. Check it carefully.")}</p>{/if}
    {:else}
      <p class="address">{request.url}</p>
      <p class="st-error">{t("This address cannot be opened: only encrypted pages are allowed.")}</p>
    {/if}
  {:else if request.mode === "sign_in"}
    {#if opened || authorization?.state === "pending"}<p class="st-hint" role="status">{t("Finish in the browser…")}</p>{/if}
    {#if authorization?.state === "error" && authorization.error}<p class="st-error" role="alert">{authorization.error}</p>{/if}
  {/if}

  {#if problem || extensions.error}<p class="st-error" role="alert">{problem || extensions.error}</p>{/if}

  {#if request.mode === "form"}
    <form novalidate onsubmit={send}>
      <ElicitationForm {fields} {values} {errors} />
      <div class="actions">
        <button class="st-btn st-btn--primary" type="submit" disabled={sending || unsupported}>{t("Send")}</button>
        <button class="st-btn" type="button" disabled={sending} onclick={() => answer("decline")}>{t("Decline")}</button>
      </div>
      {#if unsupported}<p class="st-error">{t("This request has a field that cannot be shown here. Decline it.")}</p>{/if}
    </form>
  {:else}
    <div class="actions">
      {#if request.mode === "sign_in"}
        <button class="st-btn st-btn--primary" type="button" disabled={sending} onclick={signIn}>
          {opened || authorization?.state === "pending" ? t("Open again") : t("Sign in")}
        </button>
        <button class="st-btn" type="button" disabled={sending} onclick={() => answer("decline")}>{t("Skip")}</button>
      {:else}
        {#if opened}
          <button class="st-btn st-btn--primary" type="button" disabled={sending} onclick={() => answer("accept")}>{t("I am done")}</button>
          <button class="st-btn" type="button" onclick={openPage}>{t("Open again")}</button>
        {:else if url}
          <button class="st-btn st-btn--primary" type="button" onclick={openPage}>{t("Open page")}</button>
        {/if}
        <button class="st-btn" type="button" disabled={sending} onclick={() => answer("decline")}>{t("Decline")}</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .e-card {
    display: grid;
    gap: 10px;
    max-block-size: min(62dvh, 520px, 100dvh - 340px);
    padding: 12px 14px;
    overflow-y: auto;
    border-radius: calc(12px * var(--round));
    background: var(--surface);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.06),
      0 0 0 1px color-mix(in srgb, var(--primary) 32%, var(--line-strong)),
      0 10px 28px rgba(0, 0, 0, 0.28);
  }

  .e-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
  }

  .e-head strong {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    overflow-wrap: anywhere;
    text-wrap: balance;
  }

  .count {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .e-close {
    flex: none;
    width: 28px;
    height: 28px;
  }

  p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .message {
    color: var(--text-body);
    white-space: pre-wrap;
  }

  .host {
    color: var(--text);
    font-size: 18px;
    font-weight: 600;
  }

  .address {
    color: var(--muted);
    font-size: 12px;
  }

  form {
    display: grid;
    gap: 10px;
  }

  /* A long form scrolls under its buttons. */
  .actions {
    position: sticky;
    bottom: -12px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: -12px;
    padding-block: 8px 12px;
    background: var(--surface);
  }
</style>
