<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import Icon from "../Icon.svelte";
  const lines=useLines();
  let marker=$state<HTMLElement>();
  const selection=$derived(lines?.selection);
</script>

<span bind:this={marker}>
  {#if selection && marker && selection.element.contains(marker) && lines.list.length}
    <button type="button" class="st-icon-btn" aria-label={t("Send to line")} data-tooltip={t("Send to line")}
      onmousedown={e=>e.preventDefault()}
      onclick={()=>lines.share={anchor:selection.element as HTMLElement,context:{kind:"selection",text:selection.text,sessionId:lines.run.activeTask,title:lines.run.title.slice(0,200)}}}>
      <Icon name="lines" size={14}/>
    </button>
  {/if}
</span>
<style>
  span {display:contents}
</style>
