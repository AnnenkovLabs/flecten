<script lang="ts">
  import { asksPerson, browserRequests, requestAction, requestLines } from "../../lib/browser/requests";
  import { t } from "../../lib/i18n.svelte";
  import type { RunAction } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import RequestCard from "./RequestCard.svelte";

  /** What a `browser_act` call asked the person to do: the open card, then the folded line. */
  let { action, sessionId }: { action: RunAction; sessionId: string } = $props();

  const requests = browserRequests();
  const lines = $derived(requestLines(action.detail?.resultData));
  const browser = $derived(requests?.store.states[sessionId]);
  const request = $derived(
    action.running && asksPerson(action.detail?.input) ? browser?.handoff : undefined,
  );

  function open(id: number): void {
    requests?.open(sessionId);
    void requests?.store.take(sessionId, id);
  }
</script>

{#if request && requests?.canOpen()}
  <RequestCard
    title={request.text}
    place={request.site}
    placeIcon="browser"
    picture={request.picture ? `data:image/jpeg;base64,${request.picture}` : undefined}
    actionLabel={requestAction(request.kind)}
    onOpen={() => open(request.pageId)}
    active={browser?.control === "person"
      ? {
          status: t("In progress"),
          label: t("Done"),
          onDone: () => void requests.store.run({ action: "control", sessionId, holder: "agent" }),
        }
      : undefined}
    decline={{
      label: t("I can't do this"),
      onClick: () => void requests.store.run({ action: "decline", sessionId, id: request.id }),
    }}
  />
{/if}
{#each lines as line}
  <p class="folded">
    <Icon name={line.done ? "check" : "x"} size={13} />{line.text}
  </p>
{/each}

<style>
  .folded {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: var(--space-2) 0 0;
    color: var(--muted);
    font-size: 12.5px;
  }
</style>
