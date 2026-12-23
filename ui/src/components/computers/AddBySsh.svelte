<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { Computer, ComputerErrorCode, ComputerStep } from "../../../../shared/computers";
  import { computers } from "../../lib/computers/store.svelte";
  import { computerErrorText, stepText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import Combobox from "../controls/Combobox.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  let { onAdded }: { onAdded: (computer: Computer) => void } = $props();
  let host = $state("");
  let hosts = $state.raw<string[]>([]);
  /** The destination being set up right now. */
  let pending = $state("");
  /** The destination where Flecten has to be installed first. */
  let missing = $state("");
  let failure = $state<{ host: string; code: ComputerErrorCode | undefined; message: string }>();
  let passed = $state.raw<ComputerStep[]>([]);
  const target = $derived(host.trim());
  const asking = $derived(!!missing && missing === target);
  const steps = $derived(passed.length ? passed : (["connecting"] as const));
  const options = $derived(hosts.map((name) => ({ value: name, label: name })));

  onMount(() => {
    void computers.hosts().then((found) => (hosts = found));
  });

  $effect(() => {
    const now = computers.step;
    if (!now || now.host !== untrack(() => pending) || untrack(() => passed).includes(now.step)) return;
    passed = [...untrack(() => passed), now.step];
  });

  async function connect(to: string, install: boolean): Promise<void> {
    if (!to || pending) return;
    failure = undefined;
    missing = "";
    passed = [];
    pending = to;
    const computer = await computers.ssh(to, install);
    pending = "";
    if (computer) {
      host = "";
      onAdded(computer);
    } else if (computers.errorCode === "ssh_missing" && !install) {
      missing = to;
    } else {
      failure = { host: to, code: computers.errorCode, message: computers.error };
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!asking) void connect(target, false);
  }
</script>

<form class="st-group" onsubmit={submit}>
  <div class="st-card">
    <SettingsRow stacked title={t("Computer")}>
      <Combobox class="st-input" aria-label={t("Computer")} aria-invalid={!!failure} placeholder="user@host" spellcheck="false" readonly={!!pending} bind:value={host} {options} />
      <span class="st-hint">{t("Flecten uses your SSH keys. Nothing is opened to the internet.")}</span>
    </SettingsRow>
  </div>
  {#if failure}
    <div role="alert">
      <p class="st-error">{computerErrorText(failure.code, failure.host, failure.message)}</p>
      {#if failure.code === "ssh_host_key"}
        <span class="command"><code class="st-mono">ssh {failure.host}</code><CopyButton text={`ssh ${failure.host}`} label={t("Copy command")} /></span>
      {/if}
    </div>
  {/if}
  {#if pending}
    <ol class="steps" role="status">
      {#each steps as step, index (step)}
        <li class:current={index === steps.length - 1}>
          {#if index === steps.length - 1}<Spinner />{:else}<Icon name="check" size={12} />{/if}
          {stepText(step)}
        </li>
      {/each}
    </ol>
  {:else if asking}
    <p class="st-hint" role="status">{computerErrorText("ssh_missing", missing, "")}</p>
    <div class="actions">
      <button class="st-btn st-btn--primary" type="button" onclick={() => connect(missing, true)}>{t("Install and connect")}</button>
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (missing = "")}>{t("Not now")}</button>
    </div>
  {:else}
    <div>
      <button class="st-btn st-btn--primary" type="submit" disabled={!target}>{t("Connect")}</button>
    </div>
  {/if}
</form>

<style>
  .st-group { gap: var(--space-3); }
  p { max-width: 64ch; margin: 0; line-height: 1.5; text-wrap: pretty; overflow-wrap: anywhere; }
  .command { display: inline-flex; align-items: center; gap: 8px; max-width: 100%; margin-top: 6px; padding: 2px 4px 2px 10px; border-radius: calc(8px * var(--round)); background: var(--surface); }
  .command code { min-width: 0; font-size: 12px; color: var(--text-2); overflow-wrap: anywhere; }
  .steps { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; font-size: 13px; color: var(--muted); }
  .steps li { display: flex; align-items: center; gap: 8px; }
  .steps .current { color: var(--text); }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
