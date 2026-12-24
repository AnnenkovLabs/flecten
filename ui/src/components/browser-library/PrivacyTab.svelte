<script lang="ts">
  import PrivacyView from "./PrivacyView.svelte";
  import VaultGate from "./VaultGate.svelte";
</script>

<VaultGate>
  {#snippet children(_vault, refresh)}
    <PrivacyView {refresh} />
  {/snippet}
</VaultGate>
