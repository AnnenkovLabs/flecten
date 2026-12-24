<script lang="ts">
  import Icon from "../Icon.svelte";
  import type { IconName } from "../../lib/icons";
  import "./cards.css";

  /** A job only the person can do, asked in the chat. It knows nothing about who asks. */
  interface Props {
    title: string;
    /** Where the job waits, such as a site. */
    place: string;
    placeIcon: IconName;
    /** A picture of that place, as a data URL. */
    picture?: string | undefined;
    /** Names the job; pressing it, or the card, takes the person there. */
    actionLabel: string;
    onOpen: () => void;
    /** Set while the person is on the job: the card then offers to finish it. */
    active?: { status: string; label: string; onDone: () => void } | undefined;
    decline: { label: string; onClick: () => void };
  }

  let { title, place, placeIcon, picture, actionLabel, onOpen, active, decline }: Props = $props();
  const titleId = $props.id();
</script>

<section class="agent-card feedback-surface request" data-feedback="neutral" aria-labelledby={titleId}>
  <!-- One click target for the pointer. While the job waits, the named button below is the
       keyboard's way; during it, this is. -->
  <button class="whole" type="button" tabindex={active ? 0 : -1} aria-hidden={active ? undefined : "true"} aria-label={`${actionLabel}: ${title}`} onclick={onOpen}></button>
  <div class="body">
    {#if picture}<img src={picture} alt="" />{/if}
    <div class="text">
      <p class="agent-title" id={titleId}>{title}</p>
      <p class="agent-meta">
        <Icon name={placeIcon} size={12} />{place}{#if active}<span role="status">· {active.status}</span>{/if}
      </p>
      <div class="choices">
        {#if active}
          <button class="st-btn st-btn--primary" type="button" onclick={active.onDone}>{active.label}</button>
        {:else}
          <button class="st-btn st-btn--primary" type="button" aria-describedby={titleId} onclick={onOpen}>{actionLabel}</button>
        {/if}
        <button class="st-btn st-btn--quiet" type="button" onclick={decline.onClick}>{decline.label}</button>
      </div>
    </div>
  </div>
</section>

<style>
  .request {
    position: relative;
    container-type: inline-size;
  }

  .whole {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    cursor: pointer;
  }

  /* Above the card's own click target. */
  .choices button {
    z-index: 1;
  }

  .body {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
  }

  img {
    flex: none;
    width: 160px;
    height: 100px;
    border-radius: calc(8px * var(--round));
    object-fit: cover;
    object-position: top;
    box-shadow: 0 0 0 1px var(--line);
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .agent-meta {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  @container (max-width: 390px) {
    .body {
      flex-direction: column;
    }

    img {
      width: 100%;
      height: auto;
      aspect-ratio: 16 / 9;
    }
  }
</style>
