<script lang="ts">
  import type { DocumentBuffer } from "../../lib/atlas/document.svelte";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { label, PAGE_STATUSES, stateLabel, statusLabel } from "../../lib/atlas/labels";
  import { AtlasPageTypeSchema } from "../../../../shared/atlas";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import ListProperty from "./ListProperty.svelte";

  let { doc, atlas }: { doc:DocumentBuffer; atlas:AtlasStore } = $props();
  const meta = $derived(doc.meta);
  const unique = (values: string[]) => [...new Set(values)];
  // A value nothing else uses any more stays selectable instead of silently disappearing.
  const choices = (values: string[], current = "", name = (value: string) => value) => [
    { value: "", label: t("None") },
    ...unique([...values, current]).filter(Boolean).map(value => ({ value, label: name(value) })),
  ];
  const statuses = $derived(choices([...PAGE_STATUSES, ...atlas.entries.flatMap(e => e.status ?? [])], meta.status, statusLabel));
  const milestones = $derived(choices(atlas.milestones.map(m => m.title), meta.milestone));
  const tags = $derived(unique(atlas.entries.flatMap(e => e.tags ?? [])));
  const presets = $derived([[t("Today"), 0], [t("Tomorrow"), 1], [t("In a week"), 7]] as const);
  function day(offset: number) {
    const date = new Date();
    date.setDate(date.getDate() + offset);
    return [date.getFullYear(), date.getMonth() + 1, date.getDate()].map(n => String(n).padStart(2, "0")).join("-");
  }
</script>

<aside>
  <div class="at-row">
    <h3 class="at-label">{t("Properties")}</h3>
    {#if phone.current}<button class="at-icon" aria-label={t("Close")} onclick={()=>atlas.sheet=false}><Icon name="x"/></button>{/if}
  </div>
  <fieldset disabled={!!doc.review}>
    <div class="field">
      <span>{t("Type")}</span>
      <Select class="st-input" aria-label={t("Type")} value={meta.type} options={AtlasPageTypeSchema.options.map(value=>({value,label:label(value)}))} onchange={v=>doc.field("type",v)} />
    </div>
    <div class="field">
      <span>{t("Status")}</span>
      <Select class="st-input" aria-label={t("Status")} value={meta.status ?? ""} options={statuses} onchange={v=>doc.field("status",v)} />
    </div>
    <div class="field">
      <span>{t("Milestone")}</span>
      <Select class="st-input" aria-label={t("Milestone")} value={meta.milestone ?? ""} options={milestones} onchange={v=>doc.field("milestone",v)} />
    </div>
    <div class="field stack" role="group" aria-label={t("Due")}>
      <span>{t("Due")}</span>
      <div class="chips">
        {#each presets as [name, offset]}
          <button type="button" class="st-chip" class:is-on={meta.due===day(offset)} aria-pressed={meta.due===day(offset)} onclick={()=>doc.field("due",day(offset))}>{name}</button>
        {/each}
      </div>
      <div class="date">
        <input class="st-input" type="date" aria-label={t("Due")} value={meta.due ?? ""} onchange={e=>doc.field("due",e.currentTarget.value)} />
        {#if meta.due}<button type="button" class="at-icon" aria-label={t("Clear date")} data-tooltip={t("Clear date")} onclick={()=>doc.field("due","")}><Icon name="x" size={14}/></button>{/if}
      </div>
    </div>
    {#key doc}
      <div class="field stack" role="group" aria-label={t("Tags")}>
        <span>{t("Tags")}</span>
        <ListProperty chips addLabel={t("Add tag")} values={meta.tags ?? []} suggestions={tags} limit={40} maxlength={60} onchange={v=>doc.field("tags",v)} />
      </div>
      <div class="field stack" role="group" aria-label={t("Sources")}>
        <span>{t("Sources")}</span>
        <ListProperty addLabel={t("Add source")} values={meta.sources ?? []} limit={50} maxlength={400} onchange={v=>doc.field("sources",v)} />
      </div>
    {/key}
  </fieldset>
  <section>
    <h3 class="at-label">{t("Backlinks")} <span>{doc.disk.backlinks.length}</span></h3>
    {#each doc.disk.backlinks as page}
      <button class="at-item" onclick={()=>atlas.open({...page,kind:"page"})}><Icon name="file" size={15}/>{page.title}</button>
    {/each}
  </section>
  <section>
    <h3 class="at-label">{t("Tasks")} <span>{doc.meta.sessions?.length??0}</span></h3>
    {#each doc.meta.sessions??[] as id}
      {@const task = atlas.run.sessions.find(s=>s.id===id)}
      <button class="at-item" onclick={()=>atlas.chat.open(id)}><Icon name="chat" size={15}/>{task?.title||id}
        {#if task}<small>{stateLabel(atlas.run.statusOf(task))}</small>{/if}
      </button>
    {/each}
  </section>
  <section>
    <h3 class="at-label">{t("Proposals")} <span>{doc.proposals.length}</span></h3>
    {#each doc.proposals as proposal}
      <button class="at-item" onclick={()=>{doc.review=proposal;doc.draft=undefined;atlas.sheet=false;}}>{proposal.summary}</button>
    {/each}
  </section>
</aside>
<style>
  aside {width:280px;flex:none;overflow:auto;background:var(--surface);padding:24px 18px;border-left:1px solid var(--line);font-size:13px;color:var(--text-2)}
  .at-row,h3 {display:flex;justify-content:space-between}
  span {color:var(--muted);font-weight:400}
  fieldset {display:grid;gap:6px;border:none;min-width:0;margin:16px 0;padding:0}
  .field {display:grid;grid-template-columns:74px minmax(0,1fr);align-items:center;gap:4px}
  .field :global(.st-input) {width:100%;min-width:0;font-size:13px;background:var(--bg);border-color:var(--line);padding-inline:8px}
  .field :global(.custom-combobox) {padding-right:32px}
  .stack {grid-template-columns:minmax(0,1fr);gap:6px;padding-top:8px}
  .chips {display:flex;flex-wrap:wrap;gap:4px}
  .date {display:flex;align-items:center;gap:4px}
  section {border-top:1px solid var(--line);padding:18px 0 10px}
  section h3 {margin-bottom:8px}
  @media(width < 720px){aside {position:absolute;bottom:0;width:100%;max-height:85%;z-index:6;border-radius:16px 16px 0 0;padding:12px 18px 24px}.st-chip{height:44px}}
</style>
