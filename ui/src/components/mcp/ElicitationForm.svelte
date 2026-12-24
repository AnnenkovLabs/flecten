<script lang="ts">
  import Select from "../controls/Select.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { ElicitationField } from "../../lib/settings/elicitation";
  import type { ElicitationValue } from "../../lib/settings/extension-types";

  interface Props {
    fields: ElicitationField[];
    values: Record<string, ElicitationValue>;
    errors: Record<string, string>;
  }
  let { fields, values = $bindable(), errors }: Props = $props();
  const uid = $props.id();
  const INPUTS = { email: "email", uri: "url", date: "date", "date-time": "datetime-local" } as const;

  function toggle(name: string, value: string, on: boolean): void {
    const chosen = Array.isArray(values[name]) ? (values[name] as string[]) : [];
    values[name] = on ? [...chosen, value] : chosen.filter((entry) => entry !== value);
  }
</script>

{#each fields as field (field.name)}
  {@const id = `${uid}-${field.name}`}
  {@const describedBy = [field.description ? `${id}-hint` : "", errors[field.name] ? `${id}-error` : ""].join(" ").trim() || undefined}
  {@const invalid = errors[field.name] !== undefined}
  <div class="field" data-field={field.name}>
    {#if field.type === "boolean"}
      <label class="switch-row">
        <span class="name">{field.label}</span>
        <span class="st-switch">
          <input type="checkbox" role="switch" aria-describedby={describedBy} checked={values[field.name] === true} onchange={(event) => (values[field.name] = event.currentTarget.checked)} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </span>
      </label>
    {:else if field.type === "choices"}
      <fieldset aria-describedby={describedBy}>
        <legend class="name">{field.label}{field.required ? " *" : ""}</legend>
        {#each field.choices ?? [] as choice (choice.value)}
          <label class="option">
            <input type="checkbox" checked={(values[field.name] as string[] | undefined)?.includes(choice.value)} onchange={(event) => toggle(field.name, choice.value, event.currentTarget.checked)} />
            <span>{choice.label}</span>
          </label>
        {/each}
      </fieldset>
    {:else}
      <label class="name" for={id}>{field.label}{field.required ? " *" : ""}</label>
      {#if field.type === "choice"}
        <Select {id} class="st-select" aria-describedby={describedBy} value={String(values[field.name] ?? "")} onchange={(value) => (values[field.name] = value)} options={[{ value: "", label: t("Select") }, ...(field.choices ?? [])]} />
      {:else if field.type === "number" || field.type === "integer"}
        <input class="st-input" {id} type="number" min={field.minimum} max={field.maximum} step={field.type === "integer" ? "1" : "any"} aria-invalid={invalid} aria-describedby={describedBy} value={String(values[field.name] ?? "")} oninput={(event) => (values[field.name] = event.currentTarget.value === "" ? "" : Number(event.currentTarget.value))} />
      {:else}
        <input class="st-input" {id} type={field.format ? INPUTS[field.format] : "text"} maxlength={field.maxLength} disabled={field.type === "unsupported"} aria-invalid={invalid} aria-describedby={describedBy} value={String(values[field.name] ?? "")} oninput={(event) => (values[field.name] = event.currentTarget.value)} />
      {/if}
    {/if}
    {#if field.description}<span class="st-hint" id={`${id}-hint`}>{field.description}</span>{/if}
    {#if errors[field.name]}<span class="st-error" id={`${id}-error`} role="alert">{errors[field.name]}</span>{/if}
  </div>
{/each}

<style>
  .field {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .name {
    color: var(--text);
    font-size: 12.5px;
    font-weight: 500;
    overflow-wrap: anywhere;
  }

  .switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  fieldset {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0;
  }

  .option {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    color: var(--text-2);
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  .option input {
    flex: none;
    width: 14px;
    height: 14px;
    accent-color: var(--primary);
  }

  .st-input {
    width: 100%;
    color-scheme: dark;
  }

  .st-input[aria-invalid="true"] {
    box-shadow: 0 0 0 1px var(--error);
  }
</style>
