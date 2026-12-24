<script lang="ts">
  import { serverLogo } from "../../lib/mcp/logo";
  import Icon from "../Icon.svelte";

  interface Props {
    /** Left out for a server from the public registry, where anyone can take any name. */
    id?: string | undefined;
    address?: string | undefined;
    /** The picture the server itself sent. */
    src?: string | undefined;
    /** Shown as a letter when there is no picture; without it a plug stands in. */
    name?: string | undefined;
    size?: number;
  }
  let { id, address, src, name, size = 14 }: Props = $props();
  const logo = $derived(serverLogo({ id, address }));
  /** A picture that could not be drawn; the letter takes its place. */
  let broken = $state("");
  const picture = $derived(logo && "file" in logo ? logo.file : src);
</script>

{#if logo && "icon" in logo}<Icon name={logo.icon} {size} />
{:else if logo?.ink}<span class="ink" style:width={`${size}px`} style:height={`${size}px`} style:mask-image={`url("${logo.file}")`}></span>
{:else if picture && picture !== broken}<img src={picture} alt="" width={size} height={size} onerror={() => (broken = picture)} />
{:else if name}{[...name][0]?.toLocaleUpperCase()}
{:else}<Icon name="attachment" {size} />{/if}

<style>
  .ink { flex: none; background: currentColor; mask-position: center; mask-size: contain; mask-repeat: no-repeat; }
  img { flex: none; object-fit: contain; border-radius: calc(3px * var(--round)); }
</style>
