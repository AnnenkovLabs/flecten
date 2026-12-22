<script lang="ts">
  import { formatDuration, formatLiveDuration } from "../lib/agent";
  import { i18n, t } from "../lib/i18n.svelte";
  import type { MessageImage } from "../lib/message-types";
  import {
    failureMessage,
    firstSeen,
    frameCount,
    frameRatio,
    parsePictures,
    pictureFrames,
    picturePhase,
    progressParts,
  } from "../lib/run/generated-images";
  import { textArg, toolArgs } from "../lib/tool-presentation";
  import type { RunAction } from "../lib/types";
  import GeneratedImageFrame from "./GeneratedImageFrame.svelte";

  interface Props {
    action: RunAction;
    sessionId?: string | undefined;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
  }
  let { action, sessionId, onOpenImage }: Props = $props();

  const input = $derived(toolArgs(action.detail?.input));
  const phase = $derived(picturePhase(action));
  const result = $derived(parsePictures(action.detail?.resultData));
  const count = $derived(frameCount(input.count));
  const frames = $derived(pictureFrames(phase, count, result));
  const grid = $derived(Math.max(count, frames.length) > 1);
  const ratio = $derived(frameRatio(input.aspectRatio));
  const label = $derived(textArg(input, "prompt").slice(0, 120) || t("Picture"));
  const images = $derived(
    (result?.pictures ?? []).map((picture): MessageImage => {
      const name = picture.path.split("/").at(-1) ?? picture.path;
      return {
        path: picture.path,
        label: name,
        name,
        mediaType: picture.mediaType,
        bytes: picture.bytes,
        ...(picture.attachmentId ? { attachmentId: picture.attachmentId } : {}),
      };
    }),
  );

  let now = $state(Date.now());
  $effect(() => {
    if (phase !== "pending") return;
    firstSeen(action.id);
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1_000);
    return () => clearInterval(timer);
  });
  const parts = $derived(
    progressParts(action.detail?.images, phase === "pending" ? now - firstSeen(action.id) : 0),
  );
  const stage = $derived(parts.stage === "drawing" ? t("Drawing") : t("In the queue"));
  const status = $derived(
    (phase === "pending"
      ? [
          textArg(input, "model"),
          stage,
          parts.progress === undefined
            ? ""
            : new Intl.NumberFormat(i18n.locale, { style: "percent", maximumFractionDigits: 0 }).format(parts.progress),
          parts.elapsedMs === undefined ? "" : formatLiveDuration(parts.elapsedMs),
        ]
      : [
          result?.model,
          action.detail?.durationMs ? formatDuration(action.detail.durationMs) : "",
        ]
    )
      .filter(Boolean)
      .join(" · "),
  );
</script>

{#if phase === "failed"}
  <p class="failure" role="status">{failureMessage(action.detail?.resultData, action.detail?.error)}</p>
{:else if phase === "cancelled" || phase === "interrupted"}
  <p class="stopped">{phase === "cancelled" ? t("Stopped") : t("Interrupted")}</p>
{:else if frames.length > 0}
  <div class="generated">
    <div class="pictures" class:is-grid={grid}>
      {#each frames as picture, index (index)}
        <GeneratedImageFrame
          seed={`${action.id}:${index}`}
          {ratio}
          {grid}
          {label}
          {sessionId}
          pending={phase === "pending"}
          preview={action.detail?.images?.[index]?.preview}
          picture={picture ? images[index] : undefined}
          saved={picture}
          onOpen={onOpenImage ? () => onOpenImage?.(images, index) : undefined}
        />
      {/each}
    </div>
    <p class="status">{status}</p>
    <span class="sr-only" aria-live="polite">{phase === "pending" ? stage : ""}</span>
  </div>
{/if}

<style>
  .generated {
    margin-top: 10px;
    min-width: 0;
  }

  .pictures.is-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: start;
    gap: 8px;
    max-width: 560px;
  }

  .status,
  .stopped {
    color: var(--muted);
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }

  .status {
    height: 18px;
    margin: 6px 0 0;
    overflow: hidden;
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .stopped {
    margin: 10px 0 0;
  }

  .failure {
    margin: 10px 0 0;
    color: var(--error);
    font-size: 13px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
</style>
