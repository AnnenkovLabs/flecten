<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { formatFileSize, workspaceMediaUrl } from "../../../lib/ide/media-url";
  import "./viewers.css";

  let {
    path,
    size,
    revision,
  }: {
    path: string;
    size: number;
    revision: number;
  } = $props();

  const src = $derived(workspaceMediaUrl(path, revision));
</script>

<div class="viewer-root">
  <div class="viewer-bar">
    <span class="viewer-meta">PDF</span>
    <span class="viewer-bar-spacer"></span>
    <span class="viewer-meta">{formatFileSize(size)}</span>
  </div>
  <iframe class="pdf-frame" {src} title={t("PDF preview: {0}", [path])}></iframe>
</div>
