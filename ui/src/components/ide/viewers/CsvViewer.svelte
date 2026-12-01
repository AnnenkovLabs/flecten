<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { parseDelimitedText } from "../../../lib/ide/csv";
  import "./viewers.css";
  import "./data-grid.css";

  let {
    path,
    text,
  }: {
    path: string;
    text: string;
  } = $props();

  let filter = $state("");
  let sortIndex = $state<number | null>(null);
  let sortDir = $state<"asc" | "desc">("asc");

  const parsed = $derived(parseDelimitedText(text, path));

  const visibleRows = $derived.by(() => {
    const query = filter.trim().toLowerCase();
    let rows = query
      ? parsed.rows.filter((row) => row.some((cell) => cell.toLowerCase().includes(query)))
      : parsed.rows;
    if (sortIndex !== null) {
      const col = sortIndex;
      const dir = sortDir === "asc" ? 1 : -1;
      rows = [...rows].sort((a, b) => {
        const left = a[col] ?? "";
        const right = b[col] ?? "";
        const leftNum = Number(left);
        const rightNum = Number(right);
        if (left !== "" && right !== "" && Number.isFinite(leftNum) && Number.isFinite(rightNum)) {
          return (leftNum - rightNum) * dir;
        }
        return left.localeCompare(right) * dir;
      });
    }
    return rows;
  });

  function toggleSort(index: number): void {
    if (sortIndex === index) {
      if (sortDir === "asc") sortDir = "desc";
      else sortIndex = null;
    } else {
      sortIndex = index;
      sortDir = "asc";
    }
  }
</script>

<div class="viewer-root">
  <div class="viewer-bar">
    <input
      class="viewer-search"
      type="search"
      bind:value={filter}
      placeholder={t("Filter rows…")}
      aria-label={t("Filter rows…")}
    />
    <span class="viewer-bar-spacer"></span>
    <span class="viewer-meta">
      {t("{0} rows", [visibleRows.length])} · {t("{0} columns", [parsed.headers.length])}
    </span>
    {#if parsed.truncated}
      <span class="viewer-meta">{t("Showing first 2,000 rows")}</span>
    {/if}
  </div>

  {#if parsed.headers.length === 0}
    <div class="viewer-empty">
      <p>{t("No rows to display.")}</p>
    </div>
  {:else}
    <div class="data-grid-wrap">
      <table class="data-grid">
        <thead>
          <tr>
            <th class="row-num">#</th>
            {#each parsed.headers as header, index (`${index}:${header}`)}
              <th>
                <button class="col-sort" type="button" onclick={() => toggleSort(index)}>
                  <span>{header}</span>
                  {#if sortIndex === index}
                    <span>{sortDir === "asc" ? "↑" : "↓"}</span>
                  {/if}
                </button>
              </th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each visibleRows as row, rowIndex (rowIndex)}
            <tr>
              <td class="row-num">{rowIndex + 1}</td>
              {#each row as cell, colIndex (colIndex)}
                <td title={cell}>{cell}</td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>
