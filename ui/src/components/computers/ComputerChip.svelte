<script lang="ts">
  import type { Computer } from "../../../../shared/computers";
  import { statusWord } from "../../lib/computers/status";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import Icon from "../Icon.svelte";

  let { computer }: { computer: Computer } = $props();
  const away = $derived(computer.status !== "online");
  const tooltip = $derived(
    computer.latencyMs === null || away
      ? t("This chat works on {0}", [computer.name])
      : t("This chat works on {0}, {1} ms", [computer.name, Math.round(computer.latencyMs)]),
  );
</script>

<button class="computer-chip" type="button" data-tooltip={tooltip}
  aria-label={away ? `${tooltip}, ${statusWord(computer.status)}` : tooltip}
  onclick={() => void settings.openPanel("computers")}>
  <Icon name="computer" size={13} />
  <span class="name">{computer.name}</span>
  {#if away}
    <span class="dot" aria-hidden="true"></span>
    <span>{statusWord(computer.status)}</span>
  {/if}
</button>

<style>
  .computer-chip {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    height: max(28px, var(--control-sm-h));
    padding: 0 7px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    font-size: 12.5px;
    white-space: nowrap;
    transition: background var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }
  .computer-chip:hover { background: var(--raised); color: var(--text); }
  .computer-chip:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
  .name { max-width: 120px; overflow: hidden; text-overflow: ellipsis; }
  .dot { width: 6px; height: 6px; flex: none; border-radius: 50%; background: var(--warning); }
</style>
