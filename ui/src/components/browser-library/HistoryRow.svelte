<script lang="ts">
  import type { Visit } from "../../../../shared/browser-library";
  import { webAddress } from "../../lib/browser-library/history";
  import { getDesktop } from "../../lib/desktop";
  import { i18n, t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import SelectBox from "../SelectBox.svelte";

  interface Props {
    visit: Visit;
    checked: boolean;
    onCheck: (on: boolean) => void;
    onDelete: () => void;
  }

  let { visit, checked, onCheck, onDelete }: Props = $props();
  const address = $derived(webAddress(visit.url));
  const name = $derived(visit.title || visit.url);

  function open(): void {
    if (!address) return;
    const desktop = getDesktop();
    if (desktop?.openExternal) void desktop.openExternal(address.href);
    else window.open(address.href, "_blank", "noopener");
  }
</script>

<li class="bl-visit">
  <SelectBox variant="all" label={t("Select {0}", [name])} {checked} onchange={onCheck} />
  <time class="st-hint" datetime={new Date(visit.at).toISOString()}>
    {new Date(visit.at).toLocaleTimeString(i18n.locale, { hour: "2-digit", minute: "2-digit" })}
  </time>
  <button class="bl-copy bl-grow bl-open" type="button" disabled={!address} data-tooltip={visit.url} onclick={open}>
    <strong>{name}</strong>
    <span>{address?.host ?? visit.url}</span>
  </button>
  {#if visit.by === "agent"}<span class="st-badge">{t("Agent")}</span>{/if}
  <button class="st-icon-btn" type="button" aria-label={t("Delete {0}", [name])} data-tooltip={t("Delete")} onclick={onDelete}>
    <Icon name="trash" size={14} />
  </button>
</li>
