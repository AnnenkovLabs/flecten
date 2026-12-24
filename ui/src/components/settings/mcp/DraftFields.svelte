<script lang="ts">
  import type { McpField } from "../../../../../shared/mcp";
  import { pickAttachments, pickModule } from "../../../lib/desktop";
  import { t } from "../../../lib/i18n.svelte";
  import type { Values } from "../../../lib/mcp/draft";
  import Select from "../../controls/Select.svelte";
  import SecretInput from "./SecretInput.svelte";

  let { fields, values }: { fields: McpField[]; values: Values } = $props();
  const uid = $props.id();

  async function choose(field: McpField): Promise<void> {
    const path = field.format === "folder" ? await pickModule() : (await pickAttachments())[0]?.path;
    if (path) values[field.key] = path;
  }
</script>

{#each fields as field (field.key)}
  {@const id = `${uid}-${field.key}`}
  <div class="st-field">
    <label class="st-label" for={id}>{field.label}</label>
    {#if field.description}<span class="st-hint" id={`${id}-note`}>{field.description}</span>{/if}
    <span class="mcp-input-row">
      {#if field.choices?.length || field.format === "boolean"}
        <Select
          {id}
          class="st-input"
          value={values[field.key]}
          onchange={(value) => (values[field.key] = value ?? "")}
          placeholder={t("Select")}
          options={field.format === "boolean"
            ? [{ value: "true", label: t("On") }, { value: "false", label: t("Off") }]
            : (field.choices ?? []).map((choice) => ({ value: choice, label: choice }))}
        />
      {:else if field.secret}
        <SecretInput {id} bind:value={() => values[field.key] ?? "", (value) => (values[field.key] = value ?? "")} required={field.required} placeholder={field.placeholder} />
      {:else}
        <input {id} class="st-input" type={field.format === "number" ? "number" : "text"} bind:value={() => values[field.key], (value) => (values[field.key] = String(value ?? ""))} required={field.required} placeholder={field.placeholder} spellcheck="false" autocomplete="off" aria-describedby={field.description ? `${id}-note` : undefined} />
        {#if field.format === "folder" || field.format === "file"}
          <button class="st-btn st-btn--quiet" type="button" onclick={() => choose(field)}>{field.format === "folder" ? t("Choose folder") : t("Choose file")}</button>
        {/if}
      {/if}
    </span>
  </div>
{/each}
