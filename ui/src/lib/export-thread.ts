import { t } from "./i18n.svelte";
import { toast } from "./toast.svelte";
import type { ThreadItem } from "./types";

export function exportThreadMarkdown(title: string, items: ThreadItem[]): void {
  const lines: string[] = [`# ${title}`, ""];
  for (const item of items) {
    if (item.kind === "message") {
      const heading = item.actor === "agent" ? `## ${t("From another chat")}` : t("## User");
      lines.push(heading, "", item.text, "");
    } else if (item.kind === "answer") {
      if (item.text) lines.push(t("## Response"), "", item.text, "");
      if (item.summaryHtml) lines.push(item.summaryHtml, "");
    } else if (item.kind === "run") {
      lines.push(t("## Work"));
      for (const action of item.summary.list) lines.push(`- ${action.label}`);
      lines.push("");
    } else if (item.kind === "error") {
      lines.push(t("> Error: {0}", [item.text]), "");
    }
  }
  const blob = new Blob([lines.join("\n")], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = `flecten-${new Date().toISOString().slice(0, 10)}.md`;
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  toast.show(t("Conversation saved as Markdown"));
}
