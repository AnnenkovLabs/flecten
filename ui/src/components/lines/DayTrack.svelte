<script lang="ts">
  import { offset, share, shift, timeAt } from "../../lib/lines/day-track";
  /** One time, or the start and end of a stretch drawn between them. */
  let {times,labels,onChange}:{times:string[];labels:string[];onChange:(index:number,time:string)=>void}=$props();
  const hours=["12:00","18:00","00:00","06:00"];
  let track=$state<HTMLDivElement>();
  let handles=$state<HTMLElement[]>([]);
  let held=$state<number>();
  const stretches=$derived.by(()=>{
    const [from,to]=times;
    if(!from || !to) return [];
    const a=share(from), b=share(to);
    return a<=b?[[a,b]]:[[a,1],[0,b]];
  });
  function timeUnder(event:PointerEvent) {
    const box=track?.getBoundingClientRect();
    return box && timeAt((event.clientX-box.left)/box.width);
  }
  function grab(event:PointerEvent) {
    const time=timeUnder(event);
    if(event.button || !time) return;
    event.preventDefault();
    const far=(value:string)=>Math.abs(offset(value)-offset(time));
    held=times.reduce((best,value,i)=>far(value)<far(times[best]??value)?i:best,0);
    track?.setPointerCapture(event.pointerId);
    handles[held]?.focus({preventScroll:true});
    onChange(held,time);
  }
  function drag(event:PointerEvent) {
    const time=timeUnder(event);
    if(held!==undefined && time && time!==times[held]) onChange(held,time);
  }
  const steps:Record<string,number>={ArrowRight:1,ArrowUp:1,ArrowLeft:-1,ArrowDown:-1,PageUp:4,PageDown:-4};
  function key(event:KeyboardEvent,index:number) {
    const by=steps[event.key];
    if(!by) return;
    event.preventDefault();
    onChange(index,shift(times[index]??"",by));
  }
</script>
<div class="day">
  <div class="track" bind:this={track} role="presentation" onpointerdown={grab} onpointermove={drag} onpointerup={()=>held=undefined} onpointercancel={()=>held=undefined}>
    <span class="rail">
      {#each stretches as [from=0,to=0]}<span class="stretch" style:left="{from*100}%" style:width="{(to-from)*100}%"></span>{/each}
    </span>
    {#each times as time,i}
      <span class="handle" class:before={share(time)>0.93 || (times.length>1 && i===0 && share(time)>0.07)} class:after={share(time)<0.07 || (i===1 && share(time)<=0.93)} style:left="{share(time)*100}%" bind:this={handles[i]}
        role="slider" tabindex="0" aria-label={labels[i]} aria-valuemin={0} aria-valuemax={1439} aria-valuenow={offset(time)} aria-valuetext={time} onkeydown={e=>key(e,i)}>
        <output>{time}</output>
      </span>
    {/each}
  </div>
  <div class="hours" aria-hidden="true">{#each hours as hour}<span>{hour}</span>{/each}</div>
</div>
<style>
  .day {display:grid;gap:4px;padding-top:20px}
  .track {position:relative;height:32px;display:flex;align-items:center;cursor:pointer;touch-action:none;user-select:none}
  .rail {position:relative;width:100%;height:12px;border-radius:calc(6px * var(--round));background:var(--raised);overflow:hidden}
  .stretch {position:absolute;inset-block:0;background:var(--primary);opacity:.45}
  .handle {position:absolute;top:4px;width:12px;height:24px;margin-left:-6px;border-radius:calc(6px * var(--round));background:var(--primary);box-shadow:0 0 0 3px var(--bg);cursor:grab}
  .track:active .handle {cursor:grabbing}
  .handle:focus-visible {outline:2px solid var(--text);outline-offset:2px}
  .handle::after {content:"";position:absolute;inset:-10px -16px}
  output {position:absolute;bottom:calc(100% + 4px);left:50%;translate:-50%;color:var(--text);font-size:13px;font-weight:600;line-height:1.2;font-variant-numeric:tabular-nums}
  .before output {left:auto;right:0;translate:none}
  .after output {left:0;translate:none}
  .hours {display:grid;grid-template-columns:repeat(4,1fr);color:var(--muted);font-size:11px;font-variant-numeric:tabular-nums}
</style>
