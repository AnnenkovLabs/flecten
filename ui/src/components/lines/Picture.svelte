<script lang="ts">
  import type { LinesLine, LinesLineState } from "../../../../shared/lines";
  import { attachMascot, type MascotOptions } from "../../lib/lines/mascot/stage";
  import { layoutFor } from "../../lib/lines/mascot/view";

  let { line, size = 36, activity = "idle", paused = false, unread = 0 }: {
    line: Pick<LinesLine,"name"|"shape">; size?: number; activity?: LinesLineState["activity"]; paused?: boolean; unread?: number;
  } = $props();
  let failed = $state(false);
  const layout = $derived(layoutFor(size));
  const options = $derived<MascotOptions>({
    shape: line.shape, size, activity, paused,
    seed: Array.from(line.name).reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 997, 7) + 1,
  });
  // The soft body is drawn live on a shared canvas; the still image stands in when WebGL2 is missing or lost.
  function mascot(node: HTMLCanvasElement, initial: MascotOptions) {
    const handle = attachMascot(node, initial, () => { failed = true; });
    return { update: handle.update, destroy: handle.destroy };
  }
</script>

<span class="picture {activity}" style:width={size+"px"} style:height={size+"px"} style:--dot={size<36?"8px":"10px"} style:--dot-off={size<36?"-6px":"-2px"} aria-hidden="true">
  {#if failed}
    <img class="body" src={`./lines-mascots/${line.shape}${paused ? "-asleep" : ""}.webp`} alt="" draggable="false" style:left={`${-size*0.16}px`} style:top={`${-size*0.16}px`} style:width={`${size*1.32}px`} style:height={`${size*1.32}px`} />
  {:else}
    <canvas class="body" use:mascot={options} style:left={`${-layout.pad}px`} style:top={`${-layout.pad}px`} style:width={`${layout.box}px`} style:height={`${layout.box}px`}></canvas>
  {/if}
  {#if unread}<span class="badge">{unread>9?"9+":unread}</span>{/if}
</span>

<style>
  .picture,.badge {display:inline-grid;place-items:center;position:relative;flex:none;line-height:1;font-weight:600}
  .body {position:absolute;pointer-events:none;user-select:none}
  .waiting::after,.blocked::after {content:"";position:absolute;box-sizing:content-box;right:var(--dot-off);bottom:var(--dot-off);width:var(--dot);height:var(--dot);background:var(--lines);border:2px solid var(--picture-ring,var(--sidebar));border-radius:50%}
  .blocked::after {background:var(--warning)}
  .badge {position:absolute;right:-6px;top:-5px;min-width:18px;height:18px;padding:0 4px;border-radius:calc(12px * var(--round));background:var(--lines);color:var(--on-lines);font-size:11px;box-shadow:0 0 0 2px var(--sidebar)}
</style>
