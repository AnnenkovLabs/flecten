<script lang="ts">
  import ContactsView from "./ContactsView.svelte";
  import VaultGate from "./VaultGate.svelte";
</script>

<VaultGate>
  {#snippet children(_vault, refresh)}
    <ContactsView {refresh} />
  {/snippet}
</VaultGate>
