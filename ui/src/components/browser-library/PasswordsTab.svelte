<script lang="ts">
  import { ask } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import LockSettings from "./LockSettings.svelte";
  import LoginsView from "./LoginsView.svelte";
  import ProfileSettings from "./ProfileSettings.svelte";
  import VaultGate from "./VaultGate.svelte";

  const profiles = new Load(() => ask("profiles", { action: "profiles.list" }));
  /** A deleted profile frees its logins, so they are read again. */
  let freed = $state(0);
</script>

<VaultGate>
  {#snippet children(vault, refresh)}
    {#key freed}
      <LoginsView {refresh} profiles={profiles.value ?? []} />
    {/key}
    <ProfileSettings {profiles} onDeleted={() => freed++} />
    <LockSettings {vault} {refresh} />
  {/snippet}
</VaultGate>
