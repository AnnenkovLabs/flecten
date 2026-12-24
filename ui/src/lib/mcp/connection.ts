import type { McpEdit, McpServerDetail, McpServerView } from "../../../../shared/mcp";

/** The editable fields of the closed "Connection" part. */
export interface ConnectionForm {
  url: string;
  command: string;
  args: string;
  clientId: string;
  seconds: number;
  readOnly: boolean;
  /** The app secret; "keep" with no text sends nothing. */
  secret: { action: "keep" | "replace" | "remove"; value: string };
  saved: { name: string; action: "keep" | "replace" | "remove"; value: string }[];
  added: { name: string; value: string }[];
}

export function connectionForm(detail: McpServerDetail, server: McpServerView): ConnectionForm {
  return {
    url: detail.url ?? "",
    command: detail.command ?? "",
    args: (detail.args ?? []).join("\n"),
    clientId: detail.clientId ?? "",
    seconds: Math.round(detail.timeoutMs / 1000),
    readOnly: server.readOnly ?? false,
    secret: { action: "keep", value: "" },
    saved: detail.values.map((name) => ({ name, action: "keep", value: "" })),
    added: [],
  };
}

const lines = (text: string): string[] => text.split("\n").filter((line) => line !== "");

/** Only what differs from the saved server. Empty when nothing changed. */
export function connectionEdit(
  detail: McpServerDetail,
  server: McpServerView,
  form: ConnectionForm,
): McpEdit {
  const before = connectionForm(detail, server);
  const edit: McpEdit = {};
  if (form.url !== before.url) edit.url = form.url.trim();
  if (form.command !== before.command) edit.command = form.command.trim();
  if (form.args !== before.args) edit.args = lines(form.args);
  if (form.clientId !== before.clientId) edit.clientId = form.clientId.trim();
  if (form.seconds !== before.seconds && form.seconds > 0)
    edit.timeoutMs = Math.round(form.seconds * 1000);
  if (form.readOnly !== before.readOnly) edit.readOnly = form.readOnly;
  if (form.secret.action === "remove") edit.clientSecret = null;
  else if (form.secret.value.trim()) edit.clientSecret = form.secret.value.trim();
  const values: Record<string, string | null> = {};
  for (const entry of form.saved) {
    if (entry.action === "remove") values[entry.name] = null;
    if (entry.action === "replace" && entry.value) values[entry.name] = entry.value;
  }
  for (const entry of form.added)
    if (entry.name.trim() && entry.value) values[entry.name.trim()] = entry.value;
  if (Object.keys(values).length) edit.values = values;
  return edit;
}
