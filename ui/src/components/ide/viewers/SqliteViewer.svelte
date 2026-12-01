<script lang="ts">
  import { copyText } from "../../../lib/clipboard.svelte";
  import { t } from "../../../lib/i18n.svelte";
  import { formatFileSize } from "../../../lib/ide/media-url";
  import {
    formatSqliteCell,
    fullSqliteCellValue,
    SqliteViewerStore,
  } from "../../../lib/ide/sqlite.svelte";
  import "./viewers.css";
  import "./data-grid.css";

  let {
    path,
    revision,
  }: {
    path: string;
    revision: number;
  } = $props();

  const store = new SqliteViewerStore();
  let searchDraft = $state("");
  let copied = $state(false);

  $effect(() => {
    void revision;
    searchDraft = "";
    void store.load(path);
  });

  const tables = $derived(
    (store.inspect?.objects ?? []).filter((obj) => obj.type === "table" || obj.type === "view"),
  );
  const totalPages = $derived(
    store.tableData ? Math.max(1, Math.ceil(store.tableData.totalRows / store.tableData.limit)) : 1,
  );
  const currentPage = $derived(
    store.tableData ? Math.floor(store.tableData.offset / store.tableData.limit) + 1 : 1,
  );

  function submitSearch(event: SubmitEvent): void {
    event.preventDefault();
    void store.applySearch(searchDraft);
  }

  function queryKeydown(event: KeyboardEvent): void {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      void store.runQuery();
    }
  }

  async function copySelectedCell(): Promise<void> {
    if (!store.selectedCell) return;
    await copyText(fullSqliteCellValue(store.selectedCell.value));
    copied = true;
    setTimeout(() => (copied = false), 1400);
  }
</script>

<div class="viewer-root">
  <div class="viewer-bar">
    <div class="viewer-mode-toggle" role="group" aria-label={t("Database view")}>
      <button
        type="button"
        aria-pressed={store.mode === "data"}
        onclick={() => (store.mode = "data")}
      >
        {t("Data")}
      </button>
      <button
        type="button"
        aria-pressed={store.mode === "schema"}
        onclick={() => (store.mode = "schema")}
      >
        {t("Schema")}
      </button>
      <button
        type="button"
        aria-pressed={store.mode === "query"}
        onclick={() => (store.mode = "query")}
      >
        {t("SQL Query")}
      </button>
    </div>

    {#if store.mode === "data" && store.selectedTable}
      <form onsubmit={submitSearch}>
        <input
          class="viewer-search"
          type="search"
          bind:value={searchDraft}
          placeholder={t("Filter rows…")}
          aria-label={t("Filter rows…")}
          oninput={() => {
            if (searchDraft === "" && store.search !== "") void store.applySearch("");
          }}
        />
      </form>
    {/if}

    <span class="viewer-bar-spacer"></span>

    {#if store.inspect}
      <span class="viewer-meta">
        {t("{0} tables", [tables.length])} · {formatFileSize(store.inspect.size)}
      </span>
    {/if}
    <span class="viewer-meta">{t("Read-only")}</span>
  </div>

  {#if store.loading && !store.inspect}
    <div class="viewer-empty" role="status">
      <p>{t("Opening database…")}</p>
    </div>
  {:else if store.error && !store.inspect}
    <div class="viewer-empty" role="alert">
      <p>{store.error}</p>
    </div>
  {:else}
    <div class="sqlite-body">
      <aside class="sqlite-sidebar" aria-label={t("Tables and views")}>
        <div class="sqlite-section-title">{t("Tables and views")}</div>
        {#if tables.length === 0}
          <div class="viewer-empty">{t("No tables found.")}</div>
        {:else}
          {#each tables as item (item.name)}
            <button
              type="button"
              class="sqlite-table-item"
              class:active={store.selectedTable === item.name && store.mode === "data"}
              title={item.name}
              onclick={() => {
                searchDraft = "";
                void store.selectTable(item.name);
              }}
            >
              <span class="table-name">{item.name}</span>
              {#if item.rowCount !== undefined}
                <span class="table-count">{item.rowCount}</span>
              {/if}
            </button>
          {/each}
        {/if}
      </aside>

      <div class="sqlite-main">
        {#if store.error}
          <div class="file-notice is-error" role="alert">{store.error}</div>
        {/if}

        {#if store.mode === "schema"}
          <div class="sqlite-schema-list">
            {#each store.inspect?.objects ?? [] as obj (`${obj.type}:${obj.name}`)}
              <div class="sqlite-schema-card">
                <header>
                  <span>{obj.name}</span>
                  <span class="viewer-meta">{obj.type}</span>
                </header>
                <pre>{obj.sql ?? "--"}</pre>
              </div>
            {/each}
          </div>
        {:else if store.mode === "query"}
          <div class="sqlite-query-box">
            <textarea
              bind:value={store.sql}
              onkeydown={queryKeydown}
              placeholder={t("Write a read-only SQL query (SELECT, PRAGMA, EXPLAIN)…")}
              aria-label={t("SQL Query")}
            ></textarea>
            <div class="sqlite-query-actions">
              <button
                class="viewer-btn primary"
                type="button"
                disabled={store.runningQuery || !store.sql.trim()}
                onclick={() => void store.runQuery()}
              >
                {store.runningQuery ? t("Running…") : t("Run query")}
              </button>
              {#if store.queryResult}
                <span class="viewer-meta">
                  {t("{0} rows", [store.queryResult.rows.length])} · {store.queryResult.durationMs} ms
                  {#if store.queryResult.truncated} · {t("Truncated")}{/if}
                </span>
              {/if}
            </div>
            {#if store.queryError}
              <div class="file-notice is-error" role="alert">{store.queryError}</div>
            {/if}
          </div>

          {#if store.queryResult}
            <div class="data-grid-wrap">
              <table class="data-grid">
                <thead>
                  <tr>
                    <th class="row-num">#</th>
                    {#each store.queryResult.columns as col, index (`${index}:${col}`)}
                      <th>{col}</th>
                    {/each}
                  </tr>
                </thead>
                <tbody>
                  {#each store.queryResult.rows as row, rowIndex (rowIndex)}
                    <tr>
                      <td class="row-num">{rowIndex + 1}</td>
                      {#each row as cell, colIndex (colIndex)}
                        {@const colName = store.queryResult.columns[colIndex] ?? ""}
                        <td
                          class:is-null={cell === null}
                          class:is-blob={typeof cell === "object" && cell !== null}
                          class:is-selected={store.selectedCell?.column === colName &&
                            store.selectedCell?.value === cell}
                          onclick={() => (store.selectedCell = { column: colName, value: cell })}
                        >
                          {formatSqliteCell(cell)}
                        </td>
                      {/each}
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {:else}
            <div class="viewer-empty">
              <p>{t("Run a read-only SELECT query to inspect results.")}</p>
            </div>
          {/if}
        {:else if store.tableData}
          <div class="data-grid-wrap">
            <table class="data-grid">
              <thead>
                <tr>
                  <th class="row-num">#</th>
                  {#each store.tableData.columns as col (col.name)}
                    <th>
                      <button
                        class="col-sort"
                        type="button"
                        onclick={() => void store.toggleSort(col.name)}
                      >
                        <span>{col.name}</span>
                        {#if col.type}
                          <span class="col-type">{col.type}</span>
                        {/if}
                        {#if store.orderBy === col.name}
                          <span>{store.orderDir === "asc" ? "↑" : "↓"}</span>
                        {/if}
                      </button>
                    </th>
                  {/each}
                </tr>
              </thead>
              <tbody>
                {#each store.tableData.rows as row, rowIndex (rowIndex)}
                  <tr>
                    <td class="row-num">{store.tableData.offset + rowIndex + 1}</td>
                    {#each row as cell, colIndex (colIndex)}
                      {@const colName = store.tableData.columns[colIndex]?.name ?? ""}
                      <td
                        class:is-null={cell === null}
                        class:is-blob={typeof cell === "object" && cell !== null}
                        class:is-selected={store.selectedCell?.column === colName &&
                          store.selectedCell?.value === cell}
                        onclick={() => (store.selectedCell = { column: colName, value: cell })}
                      >
                        {formatSqliteCell(cell)}
                      </td>
                    {/each}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="viewer-bar">
            <button
              class="viewer-btn"
              type="button"
              disabled={store.offset === 0 || store.loadingTable}
              onclick={() => void store.goToPage(Math.max(0, store.offset - store.limit))}
            >
              {t("Previous")}
            </button>
            <span class="viewer-meta">{t("Page {0} of {1}", [currentPage, totalPages])}</span>
            <button
              class="viewer-btn"
              type="button"
              disabled={store.offset + store.limit >= store.tableData.totalRows ||
                store.loadingTable}
              onclick={() => void store.goToPage(store.offset + store.limit)}
            >
              {t("Next")}
            </button>
            <span class="viewer-bar-spacer"></span>
            <span class="viewer-meta">{t("{0} rows", [store.tableData.totalRows])}</span>
          </div>
        {:else}
          <div class="viewer-empty">
            <p>{t("Select a table to browse its rows.")}</p>
          </div>
        {/if}

        {#if store.selectedCell}
          <div class="cell-inspector">
            <span class="cell-inspector-col">{store.selectedCell.column}</span>
            <pre class="cell-inspector-val">{fullSqliteCellValue(store.selectedCell.value)}</pre>
            <button class="viewer-btn" type="button" onclick={() => void copySelectedCell()}>
              {copied ? t("Copied") : t("Copy")}
            </button>
            <button
              class="viewer-btn"
              type="button"
              aria-label={t("Close")}
              onclick={() => (store.selectedCell = null)}
            >
              ×
            </button>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
