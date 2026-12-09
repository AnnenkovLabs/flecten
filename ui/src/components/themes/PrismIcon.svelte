<script lang="ts">
  import type { IconName } from "../../lib/types";

  const GEMINI_SPARK_D =
    "M12 1.2c.25 0 .47.17.53.41c.21.79.48 1.56.8 2.31c1.23 2.86 3.39 5.02 6.25 6.25c.75.32 1.52.59 2.31.8c.24.06.41.28.41.53s-.17.47-.41.53a16 16 0 0 0-2.31.8c-2.86 1.23-5.02 3.39-6.25 6.25c-.32.75-.59 1.52-.8 2.31a.55.55 0 0 1-.53.41a.55.55 0 0 1-.53-.41a16 16 0 0 0-.8-2.31c-1.23-2.86-3.39-5.02-6.25-6.25a16 16 0 0 0-2.31-.8A.55.55 0 0 1 1.2 12c0-.25.17-.47.41-.53c.79-.21 1.56-.48 2.31-.8c2.86-1.23 5.02-3.39 6.25-6.25c.32-.75.59-1.52.8-2.31c.06-.24.28-.41.53-.41Z";

  const GEAR_D =
    "M12 8.8a3.2 3.2 0 1 0 0 6.4 3.2 3.2 0 0 0 0-6.4Zm7.4 6.2a1.6 1.6 0 0 0 .32 1.76l.06.06a1.9 1.9 0 1 1-2.68 2.68l-.06-.06a1.6 1.6 0 0 0-1.76-.32 1.6 1.6 0 0 0-.98 1.46V21a1.9 1.9 0 1 1-3.8 0v-.08a1.6 1.6 0 0 0-.98-1.46 1.6 1.6 0 0 0-1.76.32l-.06.06a1.9 1.9 0 1 1-2.68-2.68l.06-.06a1.6 1.6 0 0 0 .32-1.76 1.6 1.6 0 0 0-1.46-.98H3a1.9 1.9 0 1 1 0-3.8h.08a1.6 1.6 0 0 0 1.46-.98 1.6 1.6 0 0 0-.32-1.76l-.06-.06a1.9 1.9 0 1 1 2.68-2.68l.06.06a1.6 1.6 0 0 0 1.76.32h.08a1.6 1.6 0 0 0 .98-1.46V3a1.9 1.9 0 1 1 3.8 0v.08a1.6 1.6 0 0 0 .98 1.46h.08a1.6 1.6 0 0 0 1.76-.32l.06-.06a1.9 1.9 0 1 1 2.68 2.68l-.06.06a1.6 1.6 0 0 0-.32 1.76v.08a1.6 1.6 0 0 0 1.46.98H21a1.9 1.9 0 1 1 0 3.8h-.08a1.6 1.6 0 0 0-1.46.98Z";

  interface Props {
    name: IconName;
    size?: number;
    stroke?: number;
    class?: string;
    colorSpark?: boolean;
  }

  let { name, size = 18, stroke = 1.7, class: className = "", colorSpark = false }: Props = $props();
  const uid = $props.id();
</script>

<svg
  class="icon prism-icon {className}"
  data-prism-icon={name}
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  {#if name === "spark" && colorSpark}
    <defs>
      <clipPath id={`prism-spark-clip-${uid}`}>
        <path d={GEMINI_SPARK_D} />
      </clipPath>
      <filter id={`prism-spark-blur-${uid}`} x="-35%" y="-35%" width="170%" height="170%">
        <feGaussianBlur stdDeviation="2.5" />
      </filter>
    </defs>
    <g class="ai-part-spark" stroke="none">
      <path d={GEMINI_SPARK_D} fill="#4285F4" />
      <g clip-path={`url(#prism-spark-clip-${uid})`} filter={`url(#prism-spark-blur-${uid})`}>
        <ellipse cx="9.4" cy="4.4" rx="7.0" ry="6.0" fill="#EA4335" />
        <ellipse cx="4.6" cy="13.2" rx="6.2" ry="5.6" fill="#FBBC04" />
        <ellipse cx="10.4" cy="20.2" rx="6.6" ry="5.6" fill="#34A853" />
        <ellipse cx="18.0" cy="10.8" rx="6.8" ry="6.4" fill="#3B82F6" />
      </g>
    </g>
  {:else if name === "spark"}
    <path class="ai-part-spark" d={GEMINI_SPARK_D} fill="currentColor" stroke="none" />
  {:else if name === "panel-left" || name === "panel-left-close" || name === "panel-left-open"}
    <rect x="3" y="4" width="18" height="16" rx="3" />
    <path class="ai-part-rail" d="M9.2 4v16" />
  {:else if name === "edit"}
    <path d="M11 4H6.5A2.5 2.5 0 0 0 4 6.5v11A2.5 2.5 0 0 0 6.5 20h11a2.5 2.5 0 0 0 2.5-2.5V13" />
    <g class="ai-part-pen">
      <path d="M16.4 3.9a1.9 1.9 0 0 1 2.7 2.7L11.5 14.2l-3.4.8.8-3.4 7.5-7.7Z" />
    </g>
    <path d="M19 2.2v2.6M17.7 3.5h2.6" stroke-width="1.5" />
  {:else if name === "plus"}
    <g class="ai-part-plus">
      <path d="M12 5v14M5 12h14" />
    </g>
  {:else if name === "search"}
    <g class="ai-part-lens">
      <circle cx="10.8" cy="10.8" r="6.6" />
      <path d="m15.7 15.7 4.5 4.5" />
    </g>
  {:else if name === "folder" || name === "folder-open"}
    <path
      d="M3.5 18.5V6.5A2 2 0 0 1 5.5 4.5h4.1l2 2.2h6.9a2 2 0 0 1 2 2v9.8a1.5 1.5 0 0 1-1.5 1.5h-14a1.5 1.5 0 0 1-1.5-1.5Z"
    />
    <path class="ai-part-flap" d="M3.7 10.6h16.6" />
  {:else if name === "settings"}
    <g class="ai-part-gear">
      <path d={GEAR_D} />
    </g>
  {:else if name === "trash"}
    <g class="ai-part-lid">
      <path d="M4 6.5h16" />
      <path d="M9 6.5V4.8c0-.7.6-1.3 1.3-1.3h3.4c.7 0 1.3.6 1.3 1.3v1.7" />
    </g>
    <path d="M6.2 6.5 7 19.2c.06 1 .88 1.8 1.9 1.8h6.2c1.02 0 1.84-.8 1.9-1.8L17.8 6.5" />
    <path d="M10 10.5v6M14 10.5v6" />
  {:else if name === "copy"}
    <path d="M8 8V5.8C8 4.8 8.8 4 9.8 4h8.4C19.2 4 20 4.8 20 5.8v8.4c0 1-.8 1.8-1.8 1.8H16" />
    <rect class="ai-part-copy" x="4" y="8" width="12" height="12" rx="2" />
  {:else if name === "arrow-up"}
    <g class="ai-part-arrow">
      <path d="M12 19V5" />
      <path d="m6.2 10.8 5.8-5.8 5.8 5.8" />
    </g>
  {:else if name === "chevron-right"}
    <path d="m9 6 6 6-6 6" />
  {:else if name === "chevron-down"}
    <path d="m6 9 6 6 6-6" />
  {:else if name === "more"}
    <circle cx="5.5" cy="12" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="18.5" cy="12" r="1.4" fill="currentColor" stroke="none" />
  {:else if name === "layers"}
    <path d="M12 3.5 3.2 8 12 12.5 20.8 8 12 3.5Z" />
    <path d="m3.2 12 8.8 4.5 8.8-4.5" />
    <path d="m3.2 16 8.8 4.5 8.8-4.5" />
  {:else if name === "x"}
    <path class="ai-part-cross" d="M17.5 6.5 6.5 17.5M6.5 6.5l11 11" />
  {:else if name === "kanban"}
    <rect x="3.5" y="4.5" width="4.5" height="14" rx="1.4" />
    <rect x="9.75" y="4.5" width="4.5" height="9.5" rx="1.4" />
    <rect x="16" y="4.5" width="4.5" height="12" rx="1.4" />
  {/if}
</svg>
