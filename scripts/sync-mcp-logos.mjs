#!/usr/bin/env bun
// Downloads the logos of services that people connect over MCP into ui/public/mcp-logos and writes the
// generated lookup module. Run manually when the list below changes:
//   bun scripts/sync-mcp-logos.mjs
import { mkdir, readdir, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const logoDir = join(root, "ui/public/mcp-logos");
const moduleFile = join(root, "ui/src/lib/mcp/logos.generated.ts");
const SIMPLE = "https://cdn.jsdelivr.net/npm/simple-icons@16.41.0";
const GILBARBARA = "https://raw.githubusercontent.com/gilbarbara/logos/main/logos";
const SVGL = "https://svgl.app/library";
const MAX_LOGO_BYTES = 64 * 1024;
const FORBIDDEN = ["<script", "<foreignobject", "javascript:", "<image", "@import"];

// Simple Icons: name of the icon, then server ids and domains when they differ from it.
const FROM_SIMPLE = `
linear linear.app | sentry sentry.dev sentry.io | atlassian atlassian.com atlassian.net | jira | confluence
supabase supabase.com | posthog posthog.com | asana asana.com | airtable airtable.com | intercom intercom.com
figma figma.com | notion notion.com notion.so | stripe stripe.com | github github.com githubcopilot.com
gitlab gitlab.com | cloudflare cloudflare.com | neon neon.tech neon.com | vercel vercel.com
huggingface huggingface.co hugging-face | webflow webflow.com | googlechrome chrome chrome-devtools
paypal paypal.com | trello trello.com | clickup clickup.com | discord discord.com | telegram telegram.org
zapier zapier.com | n8n n8n.io | make make.com | hubspot hubspot.com | shopify shopify.com shopify.dev
square squareup.com | mailchimp mailchimp.com | googledrive google-drive gdrive drive | gmail
googlecalendar google-calendar | googlesheets google-sheets | googledocs google-docs
googlemaps google-maps | googlecloud google-cloud gcloud | googleanalytics google-analytics
firebase | google google.com googleapis.com | docker docker.com | kubernetes k8s | postgresql postgres
mysql | mariadb | sqlite | mongodb mongodb.com | redis redis.io redis.com | elasticsearch elastic.co
clickhouse clickhouse.com clickhouse.cloud | snowflake snowflakecomputing.com | databricks databricks.com
qdrant qdrant.io | milvus | neo4j | duckdb | supabase | grafana grafana.com grafana.net | datadog datadoghq.com
newrelic newrelic.com | prometheus | pagerduty pagerduty.com | netlify netlify.com | render render.com
railway railway.com railway.app | flydotio fly fly.io | digitalocean digitalocean.com | terraform | ansible
jenkins | circleci circleci.com | buildkite buildkite.com | bitbucket | gitea | git | obsidian | todoist todoist.com
evernote | dropbox dropbox.com | box box.com | miro miro.com | excalidraw excalidraw.com | blender | unity | unrealengine unreal
godotengine godot | robloxstudio roblox roblox-studio | spotify | youtube | reddit | x twitter | wikipedia | brave brave-search
duckduckgo | puppeteer | selenium | storybook | sanity sanity.io | contentful contentful.com
wordpress wordpress.com wordpress.org | wix wix.com | framer framer.com | sketch | ghost
prisma prisma.io | drizzle | turso | planetscale planetscale.com | upstash upstash.com | convex convex.dev
auth0 auth0.com | clerk clerk.com | okta | algolia algolia.com | meilisearch | mapbox mapbox.com
openstreetmap | arxiv | zotero | homeassistant home-assistant | quickbooks | xero xero.com | zoom zoom.us
loom | calendly calendly.com | caldotcom cal cal.com | typeform typeform.com | whatsapp | signal
gradle | android | xcode xcodebuild | swift | nuxt nuxt.com | svelte svelte.dev | react | angular | nextdotjs next-devtools
tailwindcss tailwind | shadcnui shadcn | snyk snyk.io | sonar sonarqube sonarsource.com | mixpanel mixpanel.com
metabase | jetbrains | zendesk zendesk.com | gitbook gitbook.com | mintlify mintlify.com | expo expo.dev
flutter dart | anthropic | claude claude-code claude-desktop | cursor | windsurf |
googlegemini gemini | zedindustries zed | resend resend.com | stackoverflow stackoverflow.com
`;

// Not in Simple Icons: name, address, "ink" for one colour drawn like text or "picture" for a logo with its own
// colours, then ids and domains.
const FROM_OTHERS = [
  ["canva", `${SVGL}/canva.svg`, "picture", "canva.com"],
  ["playwright", `${SVGL}/playwright.svg`, "picture", "playwright.dev"],
  ["slack", `${SVGL}/slack.svg`, "picture", "slack.com"],
  ["deepwiki", `${SVGL}/devin.svg`, "picture", "deepwiki.com devin devin.ai"],
  ["microsoft", `${GILBARBARA}/microsoft-icon.svg`, "picture", "microsoft.com microsoft-learn"],
  ["azure", `${SVGL}/azure.svg`, "picture", "azure.com azure-devops"],
  ["aws", `${SVGL}/aws_dark.svg`, "picture", "amazonaws.com aws-knowledge aws-docs"],
  ["salesforce", `${SVGL}/salesforce.svg`, "picture", "salesforce.com"],
  ["twilio", `${GILBARBARA}/twilio-icon.svg`, "picture", "twilio.com"],
  ["sendgrid", `${GILBARBARA}/sendgrid-icon.svg`, "picture", "sendgrid.com"],
  ["segment", `${GILBARBARA}/segment-icon.svg`, "picture", "segment.com"],
  ["launchdarkly", `${GILBARBARA}/launchdarkly-icon.svg`, "ink", "launchdarkly.com"],
  ["tableau", `${GILBARBARA}/tableau-icon.svg`, "picture", "tableau.com"],
  ["monday", `${GILBARBARA}/monday-icon.svg`, "picture", "monday.com"],
  ["pinecone", `${GILBARBARA}/pinecone-icon.svg`, "ink", "pinecone.io"],
  ["amplitude", `${GILBARBARA}/amplitude-icon.svg`, "picture", "amplitude.com"],
  ["vscode", `${SVGL}/vscode.svg`, "picture", "visual-studio-code"],
  ["powerbi", `${GILBARBARA}/microsoft-power-bi.svg`, "picture", "power-bi"],
  ["linkedin", `${SVGL}/linkedin.svg`, "picture", "linkedin.com"],
  ["perplexity", `${SVGL}/perplexity.svg`, "picture", "perplexity.ai"],
  ["apify", `${GILBARBARA}/apify.svg`, "picture", "apify.com"],
  ["openai", `${SVGL}/openai_dark.svg`, "picture", "openai.com codex"],
  ["sharepoint", `${SVGL}/microsoft-sharepoint.svg`, "picture", ""],
  ["outlook", `${SVGL}/microsoft-outlook.svg`, "picture", ""],
  ["teams", `${SVGL}/microsoft-teams.svg`, "picture", "microsoft-teams"],
  ["onedrive", `${SVGL}/microsoft-onedrive.svg`, "picture", ""],
  ["excel", `${SVGL}/microsoft-excel.svg`, "picture", ""],
];
// Already in the app for the search settings, one colour each.
const LOCAL = [
  ["exa", "search-logos/exa.svg", "exa.ai"],
  ["tavily", "search-logos/tavily.svg", "tavily.com"],
  ["firecrawl", "search-logos/firecrawl.svg", "firecrawl.dev"],
  ["jina", "search-logos/jina.svg", "jina.ai"],
  ["kagi", "search-logos/kagi.svg", "kagi.com"],
];

async function fetchText(url) {
  const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.text();
}

function checked(name, text) {
  const svg = text.slice(text.indexOf("<svg")).trim();
  const lower = svg.toLowerCase();
  if (!lower.startsWith("<svg")) throw new Error(`${name}: not an svg document`);
  if (svg.length > MAX_LOGO_BYTES) throw new Error(`${name}: larger than ${MAX_LOGO_BYTES} bytes`);
  for (const token of FORBIDDEN)
    if (lower.includes(token)) throw new Error(`${name}: contains ${token}`);
  if (/\son[a-z]+\s*=/.test(lower)) throw new Error(`${name}: event handler attribute`);
  return svg;
}

/** Relative luminance; a colour darker than this disappears on the dark surface of the app. */
function tooDark(hex) {
  const [r, g, b] = [0, 2, 4].map((at) => {
    const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.09;
}

const { default: list = undefined, ...rest } = JSON.parse(
  await fetchText(`${SIMPLE}/data/simple-icons.json`),
);
const icons = list ?? rest.icons ?? Object.values(rest);
const slugs = JSON.parse(
  await fetchText("https://data.jsdelivr.com/v1/packages/npm/simple-icons@16.41.0?structure=flat"),
);
const files = new Set(slugs.files.map((file) => file.name));

await mkdir(logoDir, { recursive: true });
// Context7 sends its icon over MCP only, so that file was saved from its server by hand.
const KEPT = new Set(["context7.svg"]);
for (const name of await readdir(logoDir)) if (!KEPT.has(name)) await rm(join(logoDir, name));

const names = new Map();
const ink = [];
const skipped = [];
const register = (logo, path, words) => {
  for (const word of [logo, ...words]) if (!names.has(word)) names.set(word, path);
};

const simple = FROM_SIMPLE.split(/[|\n]/)
  .map((row) => row.trim().split(/\s+/))
  .filter((row) => row[0]);
await Promise.all(
  simple.map(async ([slug, ...words]) => {
    if (!files.has(`/icons/${slug}.svg`)) return void skipped.push(slug);
    const svg = checked(slug, await fetchText(`${SIMPLE}/icons/${slug}.svg`));
    const title = /<title>([^<]*)<\/title>/.exec(svg)?.[1];
    const decoded = title?.replaceAll("&amp;", "&").replaceAll("&#39;", "'");
    const hex = icons.find((icon) => icon.title === decoded)?.hex;
    const dark = !hex || tooDark(hex);
    await writeFile(
      join(logoDir, `${slug}.svg`),
      `${dark ? svg : svg.replace("<svg", `<svg fill="#${hex}"`)}\n`,
    );
    if (dark) ink.push(slug);
  }),
);
await Promise.all(
  FROM_OTHERS.map(async ([name, url, kind]) => {
    await writeFile(join(logoDir, `${name}.svg`), `${checked(name, await fetchText(url))}\n`);
    if (kind === "ink") ink.push(name);
  }),
);
for (const [slug, ...words] of simple)
  if (!skipped.includes(slug)) register(slug, `mcp-logos/${slug}.svg`, words);
for (const [name, , , words] of FROM_OTHERS)
  register(name, `mcp-logos/${name}.svg`, words.split(" ").filter(Boolean));
for (const [name, path, words] of LOCAL) register(name, path, words.split(" "));
register("context7", "mcp-logos/context7.svg", ["context7.com"]);

const inkPaths = [
  ...ink.map((name) => `mcp-logos/${name}.svg`),
  ...LOCAL.map(([, path]) => path),
].sort();
await writeFile(
  moduleFile,
  `// Generated by scripts/sync-mcp-logos.mjs. Do not edit by hand.
// Logos: Simple Icons (CC0-1.0), gilbarbara/logos (CC0-1.0), svgl (MIT). The marks belong to their owners.

/** Server ids and domains, each with the file of its logo. */
export const MCP_LOGOS: ReadonlyMap<string, string> = new Map([
${[...names]
  .sort(([a], [b]) => (a < b ? -1 : 1))
  .map(([word, path]) => `  [${JSON.stringify(word)}, ${JSON.stringify(path)}],`)
  .join("\n")}
]);

/** One-colour logos too dark for the app, drawn in the colour of the text. */
export const MCP_INK_LOGOS: ReadonlySet<string> = new Set([
${inkPaths.map((path) => `  ${JSON.stringify(path)},`).join("\n")}
]);
`,
);
console.log(
  `mcp logos: ${new Set(names.values()).size} logos for ${names.size} names, ${ink.length} in ink`,
);
if (skipped.length) console.log(`  not in Simple Icons: ${skipped.join(", ")}`);
