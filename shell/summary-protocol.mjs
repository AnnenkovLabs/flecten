import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { MODULE_FRAME_DOCUMENT } from "./module-frame.mjs";

// Keep in sync with SUMMARY_CSP in ui/src/lib/markdown/sanitize.ts.
const SUMMARY_CSP =
  "default-src 'none'; base-uri 'none'; connect-src 'none'; font-src data:; form-action 'none'; frame-src 'none'; img-src data: blob:; media-src data: blob:; object-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; worker-src 'none'";
let summaryShell = "";

async function summaryShellDocument(shellDir) {
  if (summaryShell.length > 0) return summaryShell;
  const script = async (name) =>
    (await readFile(join(shellDir, name), "utf8")).replaceAll("</script", "<\\/script");
  const kit = await script("summary-kit.js");
  const interactions = await script("summary-interactions.js");
  const runtime = await script("summary-runtime.js");
  summaryShell = [
    "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">",
    '<meta name="color-scheme" content="dark">',
    "<style>html,body{margin:0;max-width:100%;background:transparent}",
    "body{color:#f0efed;font-family:system-ui,sans-serif}#summary-root{max-width:100%}</style>",
    '</head><body><div id="summary-root" class="markdown summary"></div>',
    `<script>${kit}<\/script>`,
    `<script>(() => {\n${interactions}\n${runtime}\n})();<\/script>`,
    "</body></html>",
  ].join("");
  return summaryShell;
}

export async function handleSummaryProtocol(request, shellDir) {
  const url = new URL(request.url);
  if (!["shell", "module"].includes(url.host) || (url.pathname !== "/" && url.pathname !== "")) {
    return new Response("Not found", { status: 404 });
  }
  const module = url.host === "module";
  // The same flags as on the iframe: a module submits its own forms, a summary has none.
  const sandbox = module ? "allow-scripts allow-forms" : "allow-scripts";
  return new Response(module ? MODULE_FRAME_DOCUMENT : await summaryShellDocument(shellDir), {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "content-security-policy": `${SUMMARY_CSP}; sandbox ${sandbox}`,
      "cache-control": "no-store",
    },
  });
}
