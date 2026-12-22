<script lang="ts">
  import { untrack } from "svelte";
  import {
    type ImageModelsResult,
    type ImageServiceConfig,
    imageSecretKey,
    imageServiceMeta,
  } from "../../../../shared/image-generation";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import {
    ensureImages,
    imageModelId,
    imageServiceChoices,
    imageServiceGap,
    imageServiceIssue,
    loadImageModels,
    newImageServiceId,
    reusableImageProvider,
  } from "../../lib/settings/images";
  import type { HarnessSettings } from "../../lib/types";
  import Combobox from "../controls/Combobox.svelte";
  import Select from "../controls/Select.svelte";
  import ImageServiceFields from "./ImageServiceFields.svelte";

  interface Props {
    config: HarnessSettings;
    placeholder: string;
    onDone: () => void;
  }
  let { config, placeholder, onDone }: Props = $props();

  /** The "Other service" choice. Not a valid service id, so it cannot collide. */
  const OTHER = "";
  let serviceId = $state(OTHER);
  let draft = $state<ImageServiceConfig>({ headers: {} });
  /** Fixed when the service is chosen, so the fields stay while the person types. */
  let needsConnection = $state(false);
  let model = $state("");
  let useWhen = $state("");
  let result = $state<ImageModelsResult>();
  let loading = $state(false);
  let retry = $state(0);

  const choices = $derived(imageServiceChoices(config.images, settings.info?.images));
  const meta = $derived(imageServiceMeta(serviceId));

  function gapOf(id: string, entry: ImageServiceConfig | undefined): string {
    return imageServiceGap(id, entry, {
      providers: config.providers,
      saved: settings.baseline?.images?.services[id],
      info: settings.info?.images?.find((service) => service.id === id),
      cleared: settings.clearApiKeys.includes(imageSecretKey(id)),
    });
  }

  function chooseFirst(): void {
    choose(imageServiceChoices(config.images, settings.info?.images)[0]?.id ?? OTHER);
  }

  function choose(id: string): void {
    const current = config.images?.services[id];
    const next: ImageServiceConfig = current ? $state.snapshot(current) : { headers: {} };
    if (id === OTHER) next.protocol = "openai-images";
    needsConnection = id === OTHER || gapOf(id, current) !== "";
    const match = reusableImageProvider(id, config.providers);
    if (needsConnection && match && !next.provider && !next.apiKey) next.provider = match.id;
    serviceId = id;
    draft = next;
    model = "";
  }
  // Only the first choice; later changes come from the person.
  untrack(() => chooseFirst());

  const listId = $derived(serviceId || "new-service");
  const connected = $derived(
    Boolean(meta || draft.protocol) && !gapOf(listId, draft) && !imageServiceIssue(draft),
  );
  // The name does not change what the service lists.
  const listKey = $derived(connected ? JSON.stringify([listId, { ...draft, name: undefined }]) : "");

  $effect(() => {
    void retry;
    const key = listKey;
    result = undefined;
    loading = key !== "";
    if (!key) return;
    let stale = false;
    // Waits for the key or address to be typed out.
    const timer = setTimeout(async () => {
      const [id, entry] = JSON.parse(key) as [string, ImageServiceConfig];
      const answer = await loadImageModels(id, entry);
      if (stale) return;
      result = answer;
      loading = false;
    }, 600);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  const suggestions = $derived.by(() => {
    const list = new Map<string, string>((meta?.models ?? []).map((name) => [name, name]));
    for (const found of result?.models ?? [])
      if (!list.has(found.id)) list.set(found.id, found.name || found.id);
    return [...list].map(([value, label]) => ({ value, label }));
  });

  const incomplete = $derived(
    !model.trim() ||
      imageServiceIssue(draft) !== "" ||
      (!meta && (!draft.name?.trim() || !draft.protocol || !draft.baseUrl?.trim())),
  );
  const unused = $derived(
    serviceId !== OTHER && !meta && !config.images?.models.some((item) => item.service === serviceId),
  );

  function add(): void {
    const images = ensureImages(config);
    const id = serviceId || newImageServiceId(draft.name ?? "", images.services);
    // The entry must exist for a saved key to be kept.
    images.services[id] = needsConnection ? $state.snapshot(draft) : (images.services[id] ?? { headers: {} });
    images.models.push({ id: imageModelId(model, images.models), service: id, model: model.trim(), useWhen });
    onDone();
  }

  function deleteService(): void {
    delete config.images?.services[serviceId];
    settings.clearApiKeys = settings.clearApiKeys.filter((key) => key !== imageSecretKey(serviceId));
    chooseFirst();
  }

  function focusFirst(node: HTMLElement): void {
    node.querySelector("button")?.focus();
  }
</script>

<div class="model-composer" role="group" aria-label={t("Add model")} use:focusFirst>
  <div class="st-field">
    <span class="st-label">{t("Service")}</span>
    <Select class="st-select" aria-label={t("Service")} value={serviceId}
      options={[
        ...choices.map((choice) => ({ value: choice.id, label: choice.name })),
        { value: OTHER, label: t("Other service") },
      ]}
      onchange={(value) => choose(value ?? OTHER)} />
  </div>

  {#if needsConnection}
    {#key serviceId}
      <ImageServiceFields id={serviceId} entry={draft} {config} mutate={(fn) => fn(draft)} />
    {/key}
  {/if}
  {#if unused}
    <button class="st-btn st-btn--danger st-btn--sm start" type="button" onclick={deleteService}>
      {t("Delete service")}
    </button>
  {/if}

  <div class="st-field">
    <span class="st-label">{t("Model")}</span>
    <Combobox class="st-input" aria-label={t("Model")} bind:value={model} options={suggestions}
      maxlength={300} spellcheck="false" />
    {#if loading}
      <span class="st-hint" role="status">{t("Loading models…")}</span>
    {:else if result && !result.ok}
      <div class="failure" role="alert">
        <span class="st-error">{result.message}</span>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (retry += 1)}>{t("Try again")}</button>
      </div>
    {/if}
  </div>

  <label class="st-field">
    <span class="st-label">{t("When to use")}</span>
    <textarea class="st-input when" rows="2" maxlength="2000" {placeholder} bind:value={useWhen}></textarea>
  </label>

  <div class="actions">
    <button class="st-btn st-btn--primary" type="button" disabled={incomplete} onclick={add}>{t("Add")}</button>
    <button class="st-btn st-btn--quiet" type="button" onclick={onDone}>{t("Cancel")}</button>
  </div>
</div>

<style>
  .model-composer { display: flex; flex-direction: column; gap: 12px; padding: 12px; }
  .when { field-sizing: content; max-height: calc(9em + 14px); padding: 6px 10px; line-height: 1.5; resize: none; }
  .start { align-self: flex-start; }
  .failure { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .failure .st-error { min-width: 0; overflow-wrap: anywhere; }
  .actions { display: flex; gap: 8px; }
</style>
