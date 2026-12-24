<script lang="ts">
  import type { ComponentProps } from "svelte";
  import ServerLogo from "../../mcp/ServerLogo.svelte";

  let { large = false, ...logo }: Omit<ComponentProps<typeof ServerLogo>, "size"> & { large?: boolean } = $props();
</script>

<span class="mcp-icon" class:is-large={large} aria-hidden="true"><ServerLogo {...logo} size={large ? 26 : 18} /></span>
