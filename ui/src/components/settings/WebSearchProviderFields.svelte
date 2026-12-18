<script lang="ts">
  import type {
    WebSearchProviderConfig,
    WebSearchProviderId,
  } from "../../../../shared/web-search";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    id: WebSearchProviderId;
    entry: WebSearchProviderConfig;
    mutate: (fn: (target: WebSearchProviderConfig) => void) => void;
  }

  let { id, entry, mutate }: Props = $props();
</script>

{#if id === "google-cse"}
  <label class="st-field ws-span-2">
    <span class="st-label">{t("Search engine ID (cx)")}</span>
    <input
      class="st-input"
      value={entry.engineId ?? ""}
      placeholder="0123456789abcdef0:ghijklmno"
      spellcheck="false"
      oninput={(e) => {
        const v = e.currentTarget.value.trim();
        mutate((target) => {
          if (v) target.engineId = v;
          else delete target.engineId;
        });
      }}
    />
  </label>
{:else if id === "custom"}
  <div class="st-field">
    <span class="st-label">{t("HTTP method")}</span>
    <div class="ws-segmented">
      {#each ["GET", "POST"] as method (method)}
        <button
          class="ws-seg-btn"
          class:is-on={(entry.method ?? "GET") === method}
          type="button"
          onclick={() => {
            if ((entry.method ?? "GET") !== method) {
              mutate((target) => (target.method = method as "GET" | "POST"));
            }
          }}
        >
          {method}
        </button>
      {/each}
    </div>
  </div>
  <label class="st-field">
    <span class="st-label">{t("Query parameter")}</span>
    <input
      class="st-input"
      value={entry.queryParam ?? ""}
      placeholder="q"
      spellcheck="false"
      oninput={(e) => {
        const v = e.currentTarget.value.trim();
        mutate((target) => {
          if (v) target.queryParam = v;
          else delete target.queryParam;
        });
      }}
    />
  </label>
{/if}
