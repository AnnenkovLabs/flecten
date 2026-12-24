<script lang="ts">
  import type { BrowserState } from "../../../../shared/browser";
  import type { BrowserStore } from "../../lib/browser/store.svelte";
  import { t } from "../../lib/i18n.svelte";

  /** A quiet question over the page: a passkey the page asks for, or a password to keep. */
  let { store, state: browser }: { store: BrowserStore; state: BrowserState } = $props();

  const passkey = $derived(browser.passkey);
  const offer = $derived(browser.offerSave);
  let picked = $state<string>();
  const login = $derived(
    passkey?.logins.some((entry) => entry.id === picked) ? picked : passkey?.logins[0]?.id,
  );

  function answer(id: string, chosen?: string): void {
    void store.run({
      action: "passkey",
      sessionId: browser.sessionId,
      id,
      ...(chosen ? { login: chosen } : {}),
    });
  }

  function save(id: string, choice: "save" | "skip" | "never"): void {
    void store.run({ action: "saveLogin", sessionId: browser.sessionId, id, choice });
  }
</script>

{#if passkey}
  <section class="ask" aria-label={t("Passkey")}>
    <p>
      {passkey.create
        ? t("Save a passkey for {0}?", [passkey.site])
        : t("Sign in to {0} with a passkey?", [passkey.site])}
    </p>
    {#if passkey.logins.length > 1}
      <div class="logins" role="radiogroup" aria-label={t("Logins")}>
        {#each passkey.logins as entry (entry.id)}
          <label>
            <input type="radio" name="passkey-login" value={entry.id} checked={login === entry.id} onchange={() => (picked = entry.id)} />
            <span>{entry.username || passkey.site}</span>
          </label>
        {/each}
      </div>
    {/if}
    <div class="choices">
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => answer(passkey.id)}>{t("Not now")}</button>
      <button class="st-btn st-btn--primary st-btn--sm" type="button" onclick={() => answer(passkey.id, login)}>{t("Continue")}</button>
    </div>
  </section>
{:else if offer}
  <section class="ask" aria-label={t("Logins")}>
    <p>
      {offer.update
        ? t("Update the password for {0}?", [offer.site])
        : t("Save the password for {0}?", [offer.site])}
      <span class="user">{offer.username}</span>
    </p>
    <div class="choices">
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => save(offer.id, "never")}>{t("Never for this site")}</button>
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => save(offer.id, "skip")}>{t("Not now")}</button>
      <button class="st-btn st-btn--primary st-btn--sm" type="button" onclick={() => save(offer.id, "save")}>
        {offer.update ? t("Update") : t("Save")}
      </button>
    </div>
  </section>
{/if}

<style>
  .ask {
    position: absolute;
    top: 8px;
    right: 8px;
    left: 8px;
    z-index: 3;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    max-width: 640px;
    margin: 0 auto;
    padding: 10px 12px;
    border-radius: calc(10px * var(--round));
    background: var(--raised);
    box-shadow:
      inset 0 0 0 1px var(--line-strong),
      0 10px 28px rgba(0, 0, 0, 0.3);
  }

  p {
    flex: 1 1 200px;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .user {
    display: block;
    color: var(--muted);
    font-size: 12px;
    user-select: text;
  }

  .logins {
    display: flex;
    flex-basis: 100%;
    flex-direction: column;
    order: 1;
    gap: 2px;
    max-height: 132px;
    overflow-y: auto;
  }

  .logins label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    color: var(--text-2);
    font-size: 12.5px;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .logins input {
    accent-color: var(--primary);
  }

  .choices {
    display: flex;
    order: 2;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-left: auto;
  }
</style>
