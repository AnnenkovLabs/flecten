<script lang="ts">
  import type { WebSearchProviderId, WebSearchTestResult } from "../../../../shared/web-search";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { runSettingsWebSearchTest } from "../../lib/settings/web-search";
  import Icon from "../Icon.svelte";

  interface Props {
    providerId: WebSearchProviderId;
    disabled: boolean;
  }

  let { providerId, disabled }: Props = $props();

  let testQuery = $state("");
  let testResult = $state<WebSearchTestResult | null>(null);
  let lastProviderId = "";

  $effect(() => {
    if (providerId === lastProviderId) return;
    lastProviderId = providerId;
    testResult = null;
  });

  async function runTest(): Promise<void> {
    settings.testingSearch = true;
    try {
      testResult = await runSettingsWebSearchTest(settings.settings, settings.baseline, providerId, testQuery);
    } finally {
      settings.testingSearch = false;
    }
  }

  function hostOf(raw: string): string {
    try {
      return new URL(raw).hostname;
    } catch {
      return raw;
    }
  }
</script>

<div class="ws-test-box">
  <div class="ws-test-row">
    <input
      class="st-input"
      bind:value={testQuery}
      placeholder={t("Test query, e.g. latest TypeScript release")}
      aria-label={t("Test search query")}
    />
    <button
      class="st-btn st-btn--quiet"
      type="button"
      disabled={settings.testingSearch || disabled}
      onclick={runTest}
    >
      <Icon name="search" size={14} />
      {settings.testingSearch ? t("Searching…") : t("Test search")}
    </button>
  </div>

  {#if testResult}
    <div class="ws-test-result" role="status">
      <div class="ws-test-status" class:is-error={!testResult.ok}>
        <Icon name={testResult.ok ? "check" : "x"} size={13} />
        <span>{testResult.message}</span>
        <span class="ws-test-meta">{testResult.latencyMs} ms</span>
      </div>
      {#if testResult.answer}
        <p class="ws-test-answer">{testResult.answer}</p>
      {/if}
      {#if testResult.results && testResult.results.length > 0}
        <ul class="ws-test-list">
          {#each testResult.results as item (item.url)}
            <li class="ws-test-item">
              <a href={item.url} target="_blank" rel="noreferrer">{item.title || item.url}</a>
              <span>{hostOf(item.url)}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>
