<script lang="ts">
  import {onMount} from "svelte";
  import type {AtlasStore} from "../../lib/atlas/store.svelte";
  import {matches} from "../../lib/atlas/links";
  import {titleOf} from "../../lib/atlas/labels";
  import {suggestionList} from "../../lib/composer/suggestion-list";
  import {t} from "../../lib/i18n.svelte";
  import KindIcon from "./KindIcon.svelte";
  let {atlas,query,choose,close}: {atlas:AtlasStore;query:string;choose:(title:string)=>void;close:()=>void}=$props();
  let active=$state(0);
  const items=$derived(matches(atlas.pages,query));
  const index=$derived(Math.max(0,Math.min(active,items.length-1)));
  onMount(()=>{void atlas.load();});
</script>
<div class="lh-menu lh-mention-menu inline-popover" id="mention-menu" role="listbox" aria-label={t("Pages")}
  use:suggestionList={{count:items.length,active:index,onMove:i=>active=i,onSelect:i=>{const item=items[i];if(item)choose(item.title);},onClose:close}}>
  {#each items as item,i}
    <button class="lh-menu-row lh-mention-row" type="button" id={"wiki-"+i} role="option" aria-selected={index===i} class:is-active={index===i}
      tabindex="-1" onmousedown={e=>e.preventDefault()} onpointermove={()=>active=i} onclick={()=>choose(item.title)}>
      <KindIcon entry={item}/>
      <span class="lh-mention-body"><span class="lh-mention-name">{titleOf(item.title)}</span><span class="lh-mention-path">{item.path}</span></span>
    </button>
  {:else}<div class="lh-menu-empty">{t("No results")}</div>{/each}
</div>
