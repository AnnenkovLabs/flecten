<script lang="ts">
  import type { Snippet } from "svelte";
  import { LinesShapeSchema, type LinesLine, type LinesLineState } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import Picture from "./Picture.svelte";

  let {draft=$bindable(),activity="idle",paused=false,children}:{draft:LinesLine;activity?:LinesLineState["activity"];paused?:boolean;children?:Snippet|undefined}=$props();
  const shapes={circle:"Ball",square:"Cushion",hexagon:"Nut",diamond:"Clover",triangle:"Droplet",ring:"Flower",star:"Star",ghost:"Ghost"} as const;
</script>
<section class="stage">
  <Picture line={{name:draft.name,shape:draft.shape}} size={112} {activity} {paused}/>
  <input class="name" required maxlength="40" placeholder={t("Name")} aria-label={t("Name")} bind:value={draft.name}/>
  {@render children?.()}
  <div class="rack" role="radiogroup" aria-label={t("Picture")}>
    {#each LinesShapeSchema.options as shape}
      <label class:chosen={draft.shape===shape} data-tooltip={t(shapes[shape])}>
        <input type="radio" name="line-picture" value={shape} checked={draft.shape===shape} aria-label={t(shapes[shape])} onchange={()=>draft.shape=shape}/>
        <Picture line={{name:shape,shape}} size={36}/>
      </label>
    {/each}
  </div>
</section>
<style>
  .stage {display:grid;justify-items:center;gap:12px;padding:24px 12px 12px;border-radius:calc(14px * var(--round));background:var(--panel);box-shadow:inset 0 0 0 1px var(--line);--picture-ring:var(--panel)}
  .name {field-sizing:content;min-width:120px;max-width:100%;padding:4px 12px;border:0;border-bottom:1px solid var(--line-strong);background:none;color:var(--text);font-size:20px;font-weight:600;line-height:1.4;text-align:center;outline:0;transition:border-color var(--t-touch) var(--ease)}
  .name:hover {border-color:var(--muted)}
  .name:focus {border-color:var(--primary)}
  .name::placeholder {color:var(--muted)}
  .rack {display:grid;grid-template-columns:repeat(8,minmax(0,1fr));gap:4px;width:100%;margin-top:4px;padding-top:12px;border-top:1px solid var(--line)}
  .rack label {position:relative;display:grid;place-items:center;height:52px;border-radius:calc(10px * var(--round));cursor:pointer;transition:background-color var(--t-touch) var(--ease)}
  .rack label:hover {background:var(--raised)}
  .rack label.chosen {background:var(--raised);box-shadow:inset 0 0 0 1px var(--primary)}
  .rack label:has(:focus-visible) {outline:2px solid var(--primary);outline-offset:1px}
  .rack input {position:absolute;inset:0;margin:0;opacity:0;cursor:pointer}
  @media(width < 720px){.rack {grid-template-columns:repeat(4,minmax(0,1fr))}}
</style>
