<script lang="ts">
  import type { IconName } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { icon, title, description }: {
    icon: IconName;
    title: string;
    description: string;
  } = $props();
</script>

<div class="workspace-empty">
  <Icon name={icon} size={26} />
  <h2>{title}</h2>
  <p>{description}</p>
</div>

<style>
  .workspace-empty {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: clamp(28px, 8vh, 80px) 20px;
    color: var(--muted);
    text-align: center;
    overflow-wrap: anywhere;
  }
  h2 {
    margin: 6px 0 0;
    color: var(--text);
    font-size: 17px;
    font-weight: 600;
    line-height: 1.3;
    text-wrap: balance;
  }
  p {
    max-width: 42ch;
    margin: 0;
    color: var(--text-2);
    font-size: 14px;
    line-height: 1.5;
    text-wrap: pretty;
  }
</style>
