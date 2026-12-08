<script lang="ts">
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";

  interface EffortOption {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    options: readonly EffortOption[];
    label: string;
    onchange: (value: string) => void;
  }

  let { value, options, label, onchange }: Props = $props();
  let open = $state(false);
  let trigger = $state<HTMLButtonElement | null>(null);

  const activeIndex = $derived(
    Math.max(
      0,
      options.findIndex((item) => item.value === value),
    ),
  );
  const currentOption = $derived(options[activeIndex] ?? options[0]);
  const isAuto = $derived(value === "auto");
  const ratio = $derived(options.length <= 1 ? 1 : activeIndex / (options.length - 1));
  const fillPercent = $derived(Math.round(ratio * 100));

  const STARS = [
    { x: 9, y: 42, s: 2.5, bright: true },
    { x: 15, y: 66, s: 1.6, bright: false },
    { x: 24, y: 30, s: 2.8, bright: true },
    { x: 31, y: 58, s: 1.8, bright: false },
    { x: 42, y: 38, s: 2.4, bright: true },
    { x: 51, y: 68, s: 1.6, bright: false },
    { x: 60, y: 32, s: 2.6, bright: true },
    { x: 68, y: 60, s: 1.9, bright: false },
    { x: 77, y: 40, s: 2.2, bright: true },
    { x: 86, y: 54, s: 1.8, bright: false },
  ];

  function selectIndex(index: number): void {
    const clamped = Math.max(0, Math.min(options.length - 1, index));
    const next = options[clamped];
    if (next && next.value !== value) onchange(next.value);
  }
</script>

<div class="prism-effort">
  <button
    bind:this={trigger}
    class="prism-effort-trigger"
    class:is-crystal={isAuto}
    type="button"
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={label}
    data-tooltip={label}
    onclick={() => (open = !open)}
  >
    <Icon name="spark" size={12} />
    <span>{currentOption?.label ?? value}</span>
  </button>

  {#if open}
    <FloatingMenu
      anchor={trigger}
      {label}
      width={296}
      maxHeight={148}
      class="prism-effort-pop"
      onClose={() => (open = false)}
    >
      <div class="effort-card">
        <div class="effort-head">
          <span class="effort-title">{label}</span>
          <strong class="effort-val" class:is-crystal={isAuto}>{currentOption?.label ?? value}</strong>
        </div>

        <div class="effort-track" class:is-crystal={isAuto}>
          {#if isAuto}
            <div class="crystal-facets" aria-hidden="true"></div>
          {:else}
            <div
              class="starfield-fill"
              style:width={`calc(30px + (100% - 30px) * ${ratio})`}
              aria-hidden="true"
            ></div>
            <div class="starfield-stars" aria-hidden="true">
              {#each STARS as star, i (i)}
                <i
                  class:is-lit={star.x <= Math.max(14, fillPercent)}
                  class:is-bright={star.bright}
                  style={`left:${star.x}%;top:${star.y}%;width:${star.s}px;height:${star.s}px`}
                ></i>
              {/each}
            </div>
            <span
              class="effort-thumb"
              style:left={`calc(15px + (100% - 30px) * ${ratio})`}
              aria-hidden="true"
            ></span>
          {/if}

          <input
            class="effort-range"
            type="range"
            min={0}
            max={Math.max(0, options.length - 1)}
            step={1}
            value={activeIndex}
            aria-label={label}
            aria-valuetext={currentOption?.label ?? value}
            oninput={(event) => selectIndex(Number(event.currentTarget.value))}
          />
        </div>
      </div>
    </FloatingMenu>
  {/if}
</div>

<style>
  .prism-effort {
    display: inline-flex;
    align-items: center;
  }

  .prism-effort-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    background: rgba(139, 92, 246, 0.14);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.12),
      inset 0 0 0 1px rgba(165, 138, 248, 0.28);
    color: #d6c8ff;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    transition:
      background var(--t-touch) var(--ease),
      box-shadow var(--t-touch) var(--ease);
  }

  .prism-effort-trigger.is-crystal {
    background: linear-gradient(125deg, rgba(215, 230, 255, 0.13), rgba(130, 160, 215, 0.08));
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.22),
      inset 0 0 0 1px rgba(218, 228, 255, 0.18);
    color: var(--text);
  }

  .prism-effort-trigger:hover {
    filter: brightness(1.1);
  }

  :global(.prism-effort-pop) {
    padding: 8px;
  }

  .effort-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px 14px 14px;
    border-radius: 10px;
    background: #12141e;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.08),
      inset 0 0 0 1px rgba(165, 138, 248, 0.24);
  }

  .effort-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .effort-title {
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 500;
  }

  .effort-val {
    color: #c1aaff;
    font-size: 13px;
    font-weight: 600;
    text-transform: capitalize;
  }

  .effort-val.is-crystal {
    color: #e4ecff;
  }

  .effort-track {
    position: relative;
    height: 30px;
    border-radius: 999px;
    overflow: hidden;
    background: #171928;
    box-shadow:
      inset 0 1px 4px rgba(0, 0, 0, 0.65),
      inset 0 0 0 1px rgba(165, 138, 248, 0.34);
  }

  .effort-track.is-crystal {
    background: linear-gradient(
      115deg,
      #2a3142 0%,
      #637089 24%,
      #dce7fa 44%,
      #485268 62%,
      #a8bce0 82%,
      #30384c 100%
    );
    box-shadow:
      inset 0 1px 1px rgba(255, 255, 255, 0.72),
      inset 0 -2px 5px rgba(10, 14, 24, 0.58),
      inset 0 0 0 1px rgba(230, 240, 255, 0.42);
  }

  .crystal-facets {
    position: absolute;
    inset: 0;
    background: linear-gradient(
      142deg,
      rgba(255, 255, 255, 0.48) 0%,
      transparent 34%,
      rgba(255, 255, 255, 0.3) 54%,
      transparent 72%,
      rgba(155, 198, 255, 0.34) 100%
    );
    pointer-events: none;
  }

  .starfield-fill {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: 999px;
    background: linear-gradient(90deg, #3c2580 0%, #6f3ef5 52%, #a662ff 100%);
    box-shadow: 0 0 22px rgba(147, 92, 255, 0.58);
    transition: width 150ms var(--ease);
    pointer-events: none;
  }

  .starfield-stars {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .starfield-stars i {
    position: absolute;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.24);
    transition: background 180ms var(--ease), box-shadow 180ms var(--ease);
  }

  .starfield-stars i.is-lit {
    background: #ffffff;
    box-shadow: 0 0 6px rgba(255, 255, 255, 0.92);
  }

  .starfield-stars i.is-lit.is-bright {
    box-shadow:
      0 0 7px rgba(255, 255, 255, 0.96),
      0 0 12px rgba(196, 174, 255, 0.8);
  }

  .effort-thumb {
    position: absolute;
    top: 3px;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    transform: translateX(-50%);
    background: radial-gradient(circle at 38% 35%, #ffffff 0%, #edf1ff 75%, #dce5ff 100%);
    box-shadow:
      0 0 14px rgba(255, 255, 255, 0.82),
      0 0 22px rgba(165, 138, 248, 0.55);
    pointer-events: none;
    transition: left 150ms var(--ease);
  }

  .effort-range {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
</style>
