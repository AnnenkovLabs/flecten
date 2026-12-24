<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { nav } from "../../../lib/mcp/servers.svelte";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import AddView from "./AddView.svelte";
  import ServerList from "./ServerList.svelte";
  import ServerView from "./ServerView.svelte";
  import "./mcp.css";

  let root = $state<HTMLElement>();
  const servers = $derived(extensions.mcp?.servers ?? []);
  const adding = $derived(
    nav.route.view === "add" || !servers.length || add.picked !== null || add.drafts.length > 0 || add.queue.length > 0,
  );

  onMount(() => {
    extensions.error = "";
    void extensions.refresh();
    return () => nav.reset();
  });

  /** Escape goes back one view before it closes Settings. */
  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
    const target = event.target;
    if (target !== document.body && !(target instanceof Node && root?.closest("dialog")?.contains(target))) return;
    if (nav.back()) event.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="settings-section mcp" aria-labelledby="settings-mcp" bind:this={root}>
  {#if extensions.error}<p class="st-error" role="alert">{extensions.error}</p>{/if}
  {#if !extensions.mcp}
    <h2 id="settings-mcp">{t("MCP servers")}</h2>
  {:else if nav.route.view === "server"}
    {#key nav.route}<ServerView id={nav.route.id} focus={nav.route.focus} />{/key}
  {:else if adding}
    <AddView first={!servers.length} />
  {:else}
    <ServerList {servers} />
  {/if}
</section>
