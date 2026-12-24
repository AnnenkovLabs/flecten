import type { McpField } from "../../../../shared/mcp";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";

interface Texts {
  description: MessageKey;
  fields?: Readonly<Record<string, { label: MessageKey; description?: MessageKey }>>;
}

/** The texts of our own popular servers, by server id. A test keeps them in step with popular.json. */
export const POPULAR_TEXTS: Readonly<Record<string, Texts>> = {
  github: {
    description: "Repositories, issues, pull requests and actions",
    fields: {
      token: {
        label: "Personal access token",
        description: "Create one at github.com/settings/personal-access-tokens",
      },
    },
  },
  linear: { description: "Issues, projects and cycles" },
  notion: { description: "Pages, databases and search" },
  sentry: { description: "Errors, traces and releases" },
  figma: { description: "Designs, components and variables" },
  atlassian: { description: "Jira issues and Confluence pages" },
  slack: { description: "Messages, channels and search" },
  supabase: { description: "Database, migrations and logs" },
  vercel: { description: "Deployments, logs and docs" },
  stripe: { description: "Payments, customers and docs" },
  cloudflare: { description: "Workers, storage and account" },
  neon: { description: "Postgres projects and branches" },
  posthog: { description: "Product analytics and flags" },
  asana: { description: "Tasks and projects" },
  airtable: { description: "Bases, tables and records" },
  canva: { description: "Designs and brand assets" },
  webflow: { description: "Sites, pages and CMS" },
  intercom: { description: "Conversations and customers" },
  context7: { description: "Current documentation of libraries" },
  huggingface: { description: "Models, datasets and papers" },
  "microsoft-learn": { description: "Microsoft and Azure documentation" },
  deepwiki: { description: "Questions about public repositories" },
  playwright: { description: "Controls a browser" },
  "chrome-devtools": { description: "Debugs a page in Chrome" },
  filesystem: {
    description: "Files in one folder outside the project",
    fields: { folder: { label: "Folder" } },
  },
};

/** Translated only when the text is still ours. Anything else is shown as the server says it. */
const say = (key: MessageKey | undefined, text: string): string => (key === text ? t(key) : text);

export const ourDescription = (id: string, text: string): string =>
  say(POPULAR_TEXTS[id]?.description, text);

export function ourField(id: string, field: McpField): McpField {
  const keys = POPULAR_TEXTS[id]?.fields?.[field.key];
  if (!keys) return field;
  const label = say(keys.label, field.label);
  return field.description
    ? { ...field, label, description: say(keys.description, field.description) }
    : { ...field, label };
}
