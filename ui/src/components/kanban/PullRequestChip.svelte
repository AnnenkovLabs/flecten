<script lang="ts">
  import type { KanbanCard } from "../../lib/kanban/types";
  import { t } from "../../lib/i18n.svelte";
  import { openLink } from "../../lib/lines/github.svelte";
  import { toast } from "../../lib/toast.svelte";
  import Icon from "../Icon.svelte";

  let { pullRequest }: { pullRequest: NonNullable<KanbanCard["pullRequest"]> } = $props();
  const states = { open: "Open", merged: "Merged", closed: "Closed" } as const;
</script>

<button class="kb-tag pr is-{pullRequest.state}" type="button" data-tooltip="{pullRequest.repo}#{pullRequest.number}"
  onclick={() => openLink(pullRequest.url).catch((error) => toast.error(String(error)))}>
  <Icon name="branch" size={11} /><span>#{pullRequest.number} {t(states[pullRequest.state])}</span>
</button>

<style>
  .pr { cursor: pointer; }
  .pr:hover { filter: brightness(1.15); }
  .is-merged { color: var(--success); background: color-mix(in srgb, var(--success) 14%, transparent); }
  .is-closed { color: var(--error); background: color-mix(in srgb, var(--error) 15%, transparent); }
</style>
