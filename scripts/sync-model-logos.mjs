#!/usr/bin/env bun
// Downloads and normalizes full-color AI model-family logos into ui/public/model-logos
// and writes ui/src/lib/model-logos.generated.ts.
// Sources: @lobehub/icons-static-svg (MIT) and bundled models.dev SVGs (MIT).
// Run manually when adding new model families:
//   bun scripts/sync-model-logos.mjs
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const logoDir = join(root, "ui/public/model-logos");
const providerLogoDir = join(root, "ui/public/provider-logos");
const moduleFile = join(root, "ui/src/lib/model-logos.generated.ts");

const LOBE_VERSION = "1.107.0";
const LOBE_URL = (name) =>
  `https://unpkg.com/@lobehub/icons-static-svg@${LOBE_VERSION}/icons/${encodeURIComponent(name)}.svg`;
const MAX_LOGO_BYTES = 128 * 1024;
const FORBIDDEN = ["<script", "<foreignobject", "javascript:", 'href="http', "href='http"];
const LIGHT_FG = "#F0EFED";
const ANGRY_TINT = "#DC4A64";
const ANGRY_FILLS = new Map([
  ["deepseek", ["#4D6BFE"]],
  ["kimi", ["#1783FF", LIGHT_FG]],
  ["qwen", ["#615CED"]],
  ["zai", [LIGHT_FG]],
]);

/**
 * Curated full-color model-family logos.
 * - `lobe`: file basename in @lobehub/icons-static-svg/icons/
 * - `provider`: fallback file basename in ui/public/provider-logos/
 * - `recolor`: exact hex/currentColor replacements for dark-surface legibility
 * - `viewBox`: optical normalization override (centered square with balanced visual mass)
 * - `strokeEnhance`: subtle stroke to keep hairline marks legible at 16px
 */
const CATALOG = [
  // Frontier & major model families
  { id: "openai", lobe: "openai", viewBox: "-1 -1 26 26" },
  { id: "codex", lobe: "codex-color", viewBox: "-1 -1 26 26" },
  { id: "dalle", lobe: "dalle-color", viewBox: "-1.5 -1.5 27 27" },
  { id: "sora", lobe: "sora-color", viewBox: "-1 -1 26 26" },
  { id: "claude", lobe: "claude-color", viewBox: "-1 -1 26 26" },
  { id: "anthropic", lobe: "anthropic", viewBox: "-1 -1 26 26" },
  { id: "gemini", lobe: "gemini-color", viewBox: "-1 -1 26 26" },
  {
    id: "gemma",
    lobe: "gemma-color",
    viewBox: "-1 -1 26 26",
    strokeEnhance: { color: "#6E9BFF", width: "0.7" },
  },
  { id: "google", lobe: "google-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "deepseek", lobe: "deepseek-color", viewBox: "-1 -1 26 26" },
  { id: "grok", lobe: "grok", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "xai", lobe: "xai", viewBox: "-1.2 -1.2 26.4 26.4" },
  {
    id: "qwen",
    lobe: "qwen-color",
    viewBox: "-1 -1 26 26",
    recolor: { "#082dff": "#615CED" },
  },
  { id: "meta", lobe: "meta-color", viewBox: "-0.8 -0.8 25.6 25.6" },
  { id: "muse", lobe: "muse-color", viewBox: "-1 -1 26 26" },
  { id: "mistral", lobe: "mistral-color", viewBox: "-1 -1 26 26" },
  { id: "kimi", lobe: "kimi-color", viewBox: "1 -2.4 24.8 24.8" },
  { id: "moonshot", lobe: "moonshot", viewBox: "-1 -1 26 26" },
  { id: "zai", lobe: "zai", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "zhipu", lobe: "zhipu-color", viewBox: "-1 -1 26 26" },
  { id: "chatglm", lobe: "chatglm-color", viewBox: "-1 -1 26 26" },
  { id: "codegeex", lobe: "codegeex-color", viewBox: "-1 -1 26 26" },
  { id: "minimax", lobe: "minimax-color", viewBox: "-1 -1 26 26" },
  { id: "hailuo", lobe: "hailuo-color", viewBox: "-1 -1 26 26" },
  { id: "cohere", lobe: "cohere-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "aya", lobe: "aya-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "perplexity", lobe: "perplexity-color", viewBox: "-1 -1 26 26" },
  { id: "nova", lobe: "nova-color", viewBox: "-1 -1 26 26" },
  { id: "microsoft", lobe: "microsoft-color", viewBox: "-2.2 -2.2 28.4 28.4" },
  { id: "nvidia", lobe: "nvidia-color", viewBox: "-0.8 -0.8 25.6 25.6" },

  // Chinese, Korean, Japanese & Asian model labs
  { id: "wenxin", lobe: "wenxin-color", viewBox: "-1 -1 26 26", recolor: { "#012F8D": "#2B6BFF" } },
  { id: "hunyuan", lobe: "hunyuan-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "doubao", lobe: "doubao-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "bytedance", lobe: "bytedance-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  {
    id: "xiaomimimo",
    provider: "xiaomi",
    viewBox: "2 2 36 36",
    recolor: { currentColor: "#FF6900" },
  },
  { id: "stepfun", lobe: "stepfun-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "ling", lobe: "ling-color", viewBox: "-1 -1 26 26", recolor: { "#144DFF": "#4C7EFF" } },
  { id: "longcat", lobe: "longcat-color", viewBox: "-1 -1 26 26" },
  { id: "yi", lobe: "yi-color", viewBox: "-1 -1 26 26" },
  { id: "baichuan", lobe: "baichuan-color", viewBox: "-1.5 -1.5 27 27" },
  {
    id: "internlm",
    lobe: "internlm-color",
    viewBox: "-1 -1 26 26",
    recolor: { "#858599": "#9FA6C4" },
  },
  { id: "sensenova", lobe: "sensenova-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "spark", lobe: "spark-color", viewBox: "-1 -1 26 26" },
  { id: "skywork", lobe: "skywork-color", viewBox: "-1 -1 26 26" },
  {
    id: "rwkv",
    lobe: "rwkv-color",
    viewBox: "-1 -1 26 26",
    recolor: { "#1D1A5C": "#5B54F5" },
  },
  { id: "kwaikat", lobe: "kwaikat", viewBox: "-1 -1 26 26" },
  { id: "kling", lobe: "kling-color", viewBox: "-1 -1 26 26" },
  { id: "kolors", lobe: "kolors-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "ai360", lobe: "ai360-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "huawei", lobe: "huawei-color", viewBox: "-1 -1 26 26", recolor: { "#C7000B": "#E5222E" } },
  { id: "xuanyuan", lobe: "xuanyuan-color", viewBox: "-1 -1 26 26" },
  { id: "upstage", lobe: "upstage-color", viewBox: "-1 -1 26 26" },
  { id: "lg", lobe: "lg-color", viewBox: "-1.8 -1.8 27.6 27.6", recolor: { "#C00C3F": "#E11D52" } },
  { id: "sakana", lobe: "sakana-color", viewBox: "-1 -1 26 26", recolor: { "#e10600": "#F03E3E" } },
  {
    id: "sarvam",
    provider: "sarvam",
    viewBox: "1 1 22 22",
    recolor: { currentColor: "#F97316" },
  },

  // Western, open-weights, specialized & niche labs
  { id: "ai21", lobe: "ai21", viewBox: "-1 -1 26 26", recolor: { currentColor: "#EC4899" } },
  { id: "ai2", lobe: "ai2-color", viewBox: "-1 -1 26 26" },
  { id: "tii", lobe: "tii-color", viewBox: "1.1 -1.5 27 27", recolor: { "#6400FF": "#8F5CFF" } },
  { id: "ibm", lobe: "ibm", viewBox: "-0.8 -0.8 25.6 25.6", recolor: { currentColor: "#5B9BFF" } },
  {
    id: "arcee",
    lobe: "arcee-color",
    viewBox: "-1.6 -3.2 26.8 26.8",
    recolor: { "#008C8C": "#14B8A6" },
  },
  { id: "liquid", lobe: "liquid", viewBox: "-1 -1 26 26" },
  { id: "inception", lobe: "inception", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "snowflake", lobe: "snowflake-color", viewBox: "-1 -1 26 26" },
  { id: "dbrx", lobe: "dbrx-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "nousresearch", lobe: "nousresearch", viewBox: "-1 -1 26 26" },
  { id: "deepcogito", lobe: "deepcogito-color", viewBox: "-1 -1 26 26" },
  {
    id: "essentialai",
    lobe: "essentialai-color",
    viewBox: "-1 -1 26 26",
    recolor: { "#31008C": "#7C4DFF", "#6A46AC": "#A88BFF" },
  },
  { id: "aionlabs", lobe: "aionlabs-color", viewBox: "-1 -1 26 26" },
  {
    id: "reflection",
    lobe: "reflection-color",
    viewBox: "-1.4 -1.4 26.8 26.8",
    recolor: { "#1E3207": "#A3E635" },
  },
  { id: "agnes", lobe: "agnesai", viewBox: "-1.5 -1.5 27 27" },
  {
    id: "poolside",
    lobe: "poolside-color",
    viewBox: "-1.2 -1.2 26.4 26.4",
    recolor: { "#4137FF": "#5264FF" },
  },
  { id: "morph", lobe: "morph-color", viewBox: "-1 -1 26 26" },
  { id: "relace", lobe: "relace", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "reka", lobe: "reka", viewBox: "-1 -1 26 26" },
  { id: "inflection", lobe: "inflection", viewBox: "-1.4 -1.4 26.8 26.8" },
  { id: "alephalpha", lobe: "alephalpha", viewBox: "-1 -1 26 26" },
  { id: "yandex", lobe: "yandex", viewBox: "-1 -1 26 26", recolor: { currentColor: "#FC3F1D" } },
  {
    id: "thinkingmachines",
    // Official favicon/app icon from thinkingmachines.ai (models.dev only ships a bracket placeholder).
    inline:
      '<svg viewBox="-0.5 -0.5 25 25" xmlns="http://www.w3.org/2000/svg"><title>Thinking Machines Lab</title><rect x="2" y="2" width="20" height="20" rx="2.6" fill="#E2E4E7"/><rect x="5.3" y="5.3" width="13.4" height="13.4" rx="1.5" fill="#2B3036"/></svg>',
    viewBox: "-0.5 -0.5 25 25",
  },
  { id: "huggingface", lobe: "huggingface-color", viewBox: "-1.5 -1.5 27 27" },
  { id: "dolphin", lobe: "dolphin", viewBox: "-1 -1 26 26", recolor: { currentColor: "#60A5FA" } },
  { id: "openchat", lobe: "openchat-color", viewBox: "-1 -1 26 26" },
  { id: "llava", lobe: "llava-color", viewBox: "-1 -1 26 26" },
  {
    id: "voyage",
    lobe: "voyage-color",
    viewBox: "-1.2 -1.2 26.4 26.4",
    recolor: { "#012E33": "#2DD4BF" },
  },
  { id: "baai", lobe: "baai", viewBox: "-1 -1 26 26" },
  { id: "perceptron", lobe: "perceptron", viewBox: "-1 -1 26 26" },
  { id: "phind", lobe: "phind", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "apple", lobe: "apple", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "stability", lobe: "stability-color", viewBox: "-1.4 -1.4 26.8 26.8" },
  { id: "flux", lobe: "flux", viewBox: "-1 -1 26 26" },
  { id: "ideogram", lobe: "ideogram", viewBox: "-1 -1 26 26" },
  { id: "midjourney", lobe: "midjourney", viewBox: "-1 -1 26 26" },
  { id: "recraft", lobe: "recraft", viewBox: "-1 -1 26 26" },
  {
    id: "briaai",
    lobe: "briaai-color",
    viewBox: "-1 -1 26 26",
    recolor: { "#5300C9": "#8A5CFF" },
  },
  { id: "suno", lobe: "suno", viewBox: "-1 -1 26 26" },
  { id: "udio", lobe: "udio-color", viewBox: "-1.2 -1.2 26.4 26.4" },
  { id: "elevenlabs", lobe: "elevenlabs", viewBox: "-1.4 -1.4 26.8 26.8" },
  { id: "openrouter", lobe: "openrouter-color", viewBox: "-1 -1 26 26" },
];

function hasEventHandler(lower) {
  for (const token of lower.split(/[\s<]+/)) {
    if (token.startsWith("on") && token.includes("=")) return true;
  }
  return false;
}

function validLogo(text) {
  const lower = text.trimStart().toLowerCase();
  if (!lower.startsWith("<svg") && !lower.startsWith("<?xml")) return "not an svg document";
  if (text.length > MAX_LOGO_BYTES) return `larger than ${MAX_LOGO_BYTES} bytes`;
  for (const token of FORBIDDEN) if (lower.includes(token)) return `contains ${token}`;
  if (hasEventHandler(lower)) return "event handler attribute";
  return undefined;
}

function normalizeSvg(raw, spec) {
  let svg = raw.trim();
  // Clean width/height/style attributes on the root <svg> so <img> scales purely via viewBox.
  svg = svg.replace(/<svg\b[^>]*>/i, (openTag) => {
    let next = openTag
      .replace(/\s+(?:width|height|style)="[^"]*"/gi, "")
      .replace(/\s+viewBox="[^"]*"/i, "");
    next = next.replace(/<svg\b/i, `<svg viewBox="${spec.viewBox}"`);
    return next;
  });

  // Apply explicit recolors first, then convert any remaining currentColor to dark-surface light.
  if (spec.recolor) {
    for (const [from, to] of Object.entries(spec.recolor)) {
      svg = svg.replaceAll(from, to);
    }
  }
  svg = svg.replaceAll("currentColor", LIGHT_FG);

  if (spec.strokeEnhance) {
    svg = svg.replace(
      "<path ",
      `<path stroke="${spec.strokeEnhance.color}" stroke-width="${spec.strokeEnhance.width}" stroke-linejoin="round" `,
    );
  }

  return `${svg}\n`;
}

async function fetchText(url) {
  const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.text();
}

await mkdir(logoDir, { recursive: true });
for (const name of await readdir(logoDir)) await rm(join(logoDir, name));

const saved = [];
const oneInk = [];
const failed = [];
let index = 0;

async function worker() {
  while (index < CATALOG.length) {
    const spec = CATALOG[index++];
    try {
      const raw = spec.inline
        ? spec.inline
        : spec.lobe
          ? await fetchText(LOBE_URL(spec.lobe))
          : await readFile(join(providerLogoDir, `${spec.provider}.svg`), "utf8");
      const normalized = normalizeSvg(raw, spec);
      const problem = validLogo(normalized);
      if (problem !== undefined) {
        failed.push(`${spec.id}: ${problem}`);
        continue;
      }
      await writeFile(join(logoDir, `${spec.id}.svg`), normalized);
      saved.push(spec.id);
      if (!normalized.replaceAll(LIGHT_FG, "").includes("#")) oneInk.push(spec.id);
      const fills = ANGRY_FILLS.get(spec.id);
      if (fills) {
        let tinted = normalized;
        for (const fill of fills) {
          if (!tinted.includes(fill)) throw new Error(`Missing logo color ${fill}`);
          tinted = tinted.replaceAll(fill, ANGRY_TINT);
        }
        const variant = `${spec.id}-angry`;
        await writeFile(join(logoDir, `${variant}.svg`), tinted);
        saved.push(variant);
      }
    } catch (error) {
      failed.push(`${spec.id}: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
}

await Promise.all(Array.from({ length: 8 }, worker));
saved.sort();
oneInk.sort();

const source = `// Generated by scripts/sync-model-logos.mjs. Do not edit by hand.
// Logos: @lobehub/icons-static-svg (MIT) and models.dev (MIT), served from ui/public/model-logos.

export const MODEL_LOGO_IDS: ReadonlySet<string> = new Set([
${saved.map((id) => `  ${JSON.stringify(id)},`).join("\n")}
]);

/** Drawn in one light ink: shown as a mask in the text color, so that they are seen on any palette. */
export const ONE_INK_LOGO_IDS: ReadonlySet<string> = new Set([
${oneInk.map((id) => `  ${JSON.stringify(id)},`).join("\n")}
]);
`;
await writeFile(moduleFile, source);
console.log(`model logos: ${saved.length} saved, ${failed.length} failed`);
for (const line of failed) console.error(`  failed ${line}`);
if (failed.length > 0) process.exit(1);
