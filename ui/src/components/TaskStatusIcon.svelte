<script lang="ts">
  import type { IconName, TaskStatusKind } from "../lib/types";
  import MorphIcon from "./MorphIcon.svelte";

  let { status, size = 14 }: { status: TaskStatusKind; size?: number } = $props();

  const icons = {
    done: "check",
    review: "search",
    stopped: "stop",
    error: "x",
    waiting: "key",
    interrupted: "refresh",
  } satisfies Record<Exclude<TaskStatusKind, "working">, IconName>;
</script>

{#if status === "working"}
  <svg class="task-wave" width={size} height={size} viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
    <rect x="1" y="5" width="2.25" height="6" rx="1.125" />
    <rect x="5" y="1" width="2.25" height="14" rx="1.125" />
    <rect x="9" y="3" width="2.25" height="10" rx="1.125" />
    <rect x="13" y="5" width="2.25" height="6" rx="1.125" />
  </svg>
{:else}
  <MorphIcon name={icons[status]} {size} stroke={2} />
{/if}

<style>
  .task-wave { display: block; color: var(--primary); }

  @media (prefers-reduced-motion: no-preference) {
    rect {
      transform-origin: center;
      animation: wave 1.32s ease-in-out infinite;
    }
    rect:nth-child(1) { animation-delay: -0.54s; }
    rect:nth-child(2) { animation-delay: -0.36s; }
    rect:nth-child(3) { animation-delay: -0.18s; }
  }

  @keyframes wave {
    0%, 100% { transform: scaleY(0.5); }
    35% { transform: scaleY(1); }
    70% { transform: scaleY(0.38); }
  }
</style>
