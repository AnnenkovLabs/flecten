<script lang="ts">
  import type { StorageMigrationState } from "../../../shared/storage-migration";
  import { i18n, t } from "../lib/i18n.svelte";
  import { modal } from "../lib/modal";
  import { overlayPresence } from "../lib/overlay-presence";
  import Icon from "./Icon.svelte";
  import "./focus-dialog.css";

  let { state: migration, computer, onStart, onRepair, onAccept, onOpenOther }: {
    state: StorageMigrationState;
    /** Name of the computer that has the chats, when it is not this one. */
    computer?: string | undefined;
    onStart: () => Promise<void>;
    /** Sets a damaged record aside and goes on. */
    onRepair: () => Promise<void>;
    onAccept: () => Promise<void>;
    /** Asks for another folder; absent where the window cannot choose one. */
    onOpenOther?: (() => void) | undefined;
  } = $props();
  let dialog: HTMLDialogElement;
  let action: HTMLButtonElement;
  let pending = $state(false);
  let error = $state("");
  const id = $props.id();
  const steps = {
    inspect: "Checking saved data",
    backup: "Backing up saved data",
    merge: "Bringing chats together",
    verify: "Checking restored chats",
    publish: "Finishing migration",
  } as const;
  let busy = $derived(pending || migration.phase === "running");
  // The migration reports the file; nothing else about it can be read.
  let damaged = $derived(migration.phase === "failed" ? migration.damaged : undefined);
  let stuck = $derived(damaged !== undefined && !damaged.canRepair);
  let heading = $derived(migration.phase === "complete"
    ? t("Your chats are ready")
    : migration.phase === "failed"
      ? t("Migration needs another try")
      : migration.phase === "running"
        ? t("Updating your saved chats")
        : t("Update your saved chats"));

  $effect(() => {
    const target = busy ? dialog : action;
    queueMicrotask(() => {
      if (dialog?.open) target?.focus({ preventScroll: true });
    });
  });

  async function submit(): Promise<void> {
    if (busy) return;
    pending = true;
    error = "";
    try { await (migration.phase === "complete" ? onAccept() : damaged?.canRepair ? onRepair() : onStart()); }
    catch (cause) { error = cause instanceof Error ? cause.message : String(cause); }
    finally { pending = false; }
  }
</script>

<dialog
  class="storage-migration focus-dialog"
  bind:this={dialog}
  use:modal={() => migration.phase === "running" ? dialog : action}
  transition:overlayPresence|global
  closedby="none"
  tabindex="-1"
  aria-labelledby={`${id}-title`}
  aria-describedby={`${id}-description`}
  oncancel={(event) => event.preventDefault()}
>
  <section class="migration-content focus-dialog__content">
    <Icon name="folder" size={30} />
    <p class="migration-eyebrow">{t("Saved chats")}{computer ? `, ${computer}` : ""}</p>
    <h1 id={`${id}-title`}>{heading}</h1>
    <p class="migration-description" id={`${id}-description`}>{migration.phase === "complete"
      ? t("Your chats are available again. Copies of the original data have been preserved.")
      : damaged
        ? stuck
          ? t("The record of this update is damaged while your chats were being moved. All copies are still in its folder. Keep a copy of the project folder and write to us.")
          : t("The record of this update is damaged, for example after a power cut. Your chats are in place. Flecten will set the record aside and check the chats again.")
      : migration.phase === "failed"
        ? t("Your original data has been preserved. Retry to continue from the saved progress.")
        : t("Flecten needs to update how your chats are stored. Your original data will be preserved.")}</p>
    {#if damaged}
      <p class="migration-path">{damaged.path}</p>
    {:else if migration.phase !== "complete"}
      <p class="migration-note">{t("If the app closes or power is lost, migration resumes when you open it again.")}</p>
    {/if}
    {#if migration.phase === "running"}
      <div class="migration-progress" role="status" aria-live="polite" aria-atomic="true">
        <p>{t(steps[migration.step])}</p>
        {#if migration.total > 0}
          <progress aria-label={t(steps[migration.step])} value={migration.completed} max={migration.total}></progress>
        {/if}
        <p class="migration-count">{t("Folders completed: {0} of {1}", [
          new Intl.NumberFormat(i18n.locale).format(migration.completed),
          new Intl.NumberFormat(i18n.locale).format(migration.total),
        ])}</p>
      </div>
    {/if}
    {#if migration.currentPath && migration.phase === "running"}
      <p class="migration-path">{migration.currentPath}</p>
    {/if}
    {#if migration.paths.length > 0 && migration.phase !== "complete"}
      <details class="migration-details">
        <summary>{t("Folders to update")}</summary>
        <ul>{#each migration.paths as path}<li>{path}</li>{/each}</ul>
      </details>
    {/if}
    {#if migration.backups.length > 0 && (migration.phase === "failed" || migration.phase === "complete")}
      <details class="migration-details">
        <summary>{t("Preserved copies")}</summary>
        <ul>{#each migration.backups as path}<li>{path}</li>{/each}</ul>
      </details>
    {/if}
    {#if error || (migration.error && !damaged)}<p role="alert" class="migration-error">{error || migration.error}</p>{/if}
    <div class="migration-actions" aria-busy={busy}>
      <button class="migration-primary" type="button" bind:this={action} disabled={busy} onclick={() => void submit()}>{migration.phase === "complete"
        ? t("Continue")
        : damaged?.canRepair
          ? t("Repair and continue")
        : migration.phase === "failed"
          ? t("Retry migration")
          : busy
            ? t("Migration in progress")
            : t("Start migration")}</button>
      {#if onOpenOther && migration.phase === "failed"}
        <button class="migration-secondary" type="button" disabled={busy} onclick={onOpenOther}>{t("Open another project")}</button>
      {/if}
    </div>
  </section>
</dialog>

<style>
  .migration-eyebrow { margin: 24px 0 12px; font-size: 13px; color: var(--muted); }
  .migration-description { margin: 18px 0 0; color: var(--text-2); font-size: 15px; line-height: 1.7; text-wrap: pretty; }
  .migration-note { margin: 12px 0 0; color: var(--muted); font-size: 13px; line-height: 1.6; text-wrap: pretty; }
  .migration-path { padding: 12px 14px; margin: 18px 0; background: var(--surface); border-radius: calc(8px * var(--round)); color: var(--text); font-size: 13px; line-height: 1.6; overflow-wrap: anywhere; user-select: text; }
  .migration-progress { margin-top: 24px; color: var(--text-2); font-size: 13px; line-height: 1.6; }
  .migration-progress p { margin: 4px 0; }
  progress { width: 100%; height: 6px; display: block; accent-color: var(--primary); margin-block: 10px; }
  .migration-count { color: var(--muted); font-variant-numeric: tabular-nums; }
  .migration-details { margin-top: 18px; color: var(--text-2); font-size: 13px; line-height: 1.6; }
  .migration-details ul { max-height: 120px; overflow-y: auto; overscroll-behavior: contain; padding: 12px 14px; margin: 10px 0 0; list-style: none; background: var(--surface); border-radius: calc(8px * var(--round)); }
  .migration-details li { overflow-wrap: anywhere; user-select: text; }
  .migration-details li + li { margin-top: 8px; }
  .migration-actions { display: flex; flex-wrap: wrap; gap: 12px; margin-top: 32px; }
  .migration-actions button { min-height: 40px; padding: 10px 18px; border: 0; border-radius: calc(8px * var(--round)); font: inherit; font-size: 14px; font-weight: 600; }
  .migration-primary { color: var(--on-primary); background: var(--primary); }
  .migration-secondary { color: var(--text); background: var(--surface); }
  .migration-error { color: var(--error); font-size: 13px; line-height: 1.5; overflow-wrap: anywhere; }
</style>
