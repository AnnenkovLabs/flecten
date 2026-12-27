<script lang="ts">
  import { formatLiveDuration } from "../lib/agent";
  import { retryStatus } from "../lib/retry-status.svelte";
  import { retryMeta } from "../lib/run-errors";
  import { themeState } from "../lib/theme.svelte";

  interface Props {
    label: string;
    glow?: boolean;
    retryUntil?: number | undefined;
  }

  let { label, glow = true, retryUntil }: Props = $props();
  // The flat Minimalism theme shows the live row without the glow.
  const showGlow = $derived(glow && themeState.current !== "minimalism");
  const until = $derived(retryUntil ?? retryStatus.until);
  let stepStartedAt = $state(Date.now());
  let now = $state(Date.now());

  // Start a fresh one-second cadence when the current step changes.
  $effect(() => {
    label;
    const started = Date.now();
    stepStartedAt = started;
    now = started;
    const timer = setInterval(() => {
      now = Date.now();
    }, 1_000);
    return () => clearInterval(timer);
  });

  const countdown = $derived(until > 0 ? retryMeta(until, now) : "");
  const elapsed = $derived(
    !countdown && now - stepStartedAt >= 2_000 ? formatLiveDuration(now - stepStartedAt) : "",
  );
  const meta = $derived(countdown || elapsed);
</script>

<div class="live-run" class:is-retrying={Boolean(countdown)} role="status">
  {#if showGlow}
    <span class="live-glow" aria-hidden="true"></span>
  {/if}
  <span class="live-dot-wrap" aria-hidden="true">
    <span class="live-dot"></span>
    <span class="live-dot-satellite"></span>
  </span>
  <span class="live-label">{label}</span>
  {#if meta}
    <span class="live-meta">{meta}</span>
  {/if}
</div>

<style>
  .live-run {
    position: relative;
    isolation: isolate;
    display: flex;
    align-items: center;
    gap: 8px;
    width: fit-content;
    max-width: 100%;
    min-height: 28px;
    margin-top: 8px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
    animation: live-in 180ms var(--ease) both;
  }

  /* Two soft lights, only moved and faded: starting a shader here froze the window at every run. */
  .live-glow {
    position: absolute;
    inset: -26px -24px;
    z-index: -1;
    overflow: hidden;
    pointer-events: none;
  }

  .live-glow::before,
  .live-glow::after {
    position: absolute;
    inset: 0;
    background: radial-gradient(closest-side, color-mix(in srgb, var(--primary) 15%, transparent), transparent);
    content: "";
    animation: live-drift 5.2s ease-in-out infinite alternate;
  }

  .live-glow::after {
    background: radial-gradient(closest-side, color-mix(in srgb, var(--primary-hover) 9%, transparent), transparent);
    animation-duration: 7.4s;
    animation-direction: alternate-reverse;
  }

  @keyframes live-drift {
    from { opacity: 0.65; transform: translateX(-14%); }
    to { opacity: 1; transform: translateX(14%); }
  }

  @keyframes live-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .live-dot-wrap {
    position: relative;
    display: block;
    width: 16px;
    height: 16px;
    flex: none;
    filter: url(#goo-tight);
  }

  .live-dot,
  .live-dot-satellite {
    position: absolute;
    top: 50%;
    left: 50%;
    border-radius: 50%;
    background: var(--primary);
    translate: -50% -50%;
  }

  .live-dot {
    width: 7px;
    height: 7px;
    animation: live-pulse 3.2s ease-in-out infinite;
  }

  .live-dot-satellite {
    width: 5px;
    height: 5px;
    opacity: 0.9;
    animation: live-orbit 3.6s var(--ease-jelly) infinite;
  }

  @keyframes live-orbit {
    0%,
    100% {
      transform: translate(0, 0) scale(0.8);
    }
    35% {
      transform: translate(4px, -2px) scale(1.35);
    }
    68% {
      transform: translate(-3px, 2px) scale(0.9);
    }
  }

  .live-label {
    background: linear-gradient(
      90deg,
      var(--muted) 0%,
      var(--text) 45%,
      var(--muted) 90%
    );
    background-size: 220% 100%;
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    animation: live-shimmer 2.4s linear infinite;
  }

  .live-meta {
    overflow: hidden;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes live-pulse {
    0%,
    100% {
      opacity: 0.4;
    }
    50% {
      opacity: 1;
    }
  }

  @keyframes live-shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -120% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .live-dot,
    .live-dot-satellite,
    .live-glow::before,
    .live-glow::after,
    .live-label {
      animation: none;
    }

    .live-label {
      background: none;
      color: var(--text-2);
    }
  }
</style>
