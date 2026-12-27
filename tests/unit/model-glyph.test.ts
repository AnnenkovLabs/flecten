import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { modelLogoUrl, resolveModelLogo } from "../../ui/src/lib/model-glyph";
import { MODEL_LOGO_IDS, ONE_INK_LOGO_IDS } from "../../ui/src/lib/model-logos.generated";

const publicDir = join(import.meta.dir, "../../ui/public");

describe("model glyph", () => {
  test("every generated model logo id has a valid dark-safe svg file", () => {
    expect(MODEL_LOGO_IDS.size).toBeGreaterThanOrEqual(80);
    for (const id of MODEL_LOGO_IDS) {
      const file = join(publicDir, modelLogoUrl(id));
      expect(existsSync(file)).toBe(true);
      const svg = readFileSync(file, "utf8");
      expect(svg.startsWith("<svg ")).toBe(true);
      expect(svg).toContain('viewBox="');
      // External <img> SVGs must resolve currentColor beforehand so marks never turn black on dark surfaces.
      expect(svg).not.toContain("currentColor");
      const inks = new Set(svg.match(/#[0-9a-f]{6}\b/gi));
      if (ONE_INK_LOGO_IDS.has(id)) expect([...inks]).toEqual(["#F0EFED"]);
      expect(svg.toLowerCase()).not.toContain("<script");
    }
  });

  test("resolves frontier and major model families from ids, namespaces, and canonical ids", () => {
    expect(resolveModelLogo("openai/gpt-5.4")).toBe("openai");
    expect(resolveModelLogo("o3-mini")).toBe("openai");
    expect(resolveModelLogo("codex-mini-latest")).toBe("codex");
    expect(resolveModelLogo("anthropic/claude-opus-4-6")).toBe("claude");
    expect(resolveModelLogo("us.anthropic.claude-sonnet-4-5-20250929-v1:0")).toBe("claude");
    expect(resolveModelLogo("google/gemini-2.5-pro")).toBe("gemini");
    expect(resolveModelLogo("google/gemma-3-27b-it")).toBe("gemma");
    expect(resolveModelLogo("deepseek/deepseek-r1")).toBe("deepseek");
    expect(resolveModelLogo("x-ai/grok-4")).toBe("grok");
    expect(resolveModelLogo("qwen/qwen3-coder-plus")).toBe("qwen");
    expect(resolveModelLogo("qwq-32b")).toBe("qwen");
    expect(resolveModelLogo("meta-llama/llama-4-maverick")).toBe("meta");
    expect(resolveModelLogo("meta/muse-spark-1.2")).toBe("muse");
    expect(resolveModelLogo("mistralai/devstral-small-2505")).toBe("mistral");
    expect(resolveModelLogo("moonshotai/kimi-k2.5")).toBe("kimi");
    expect(resolveModelLogo("z-ai/glm-5")).toBe("zai");
    expect(resolveModelLogo("minimax/minimax-m2.5")).toBe("minimax");
    expect(resolveModelLogo("cohere/command-a")).toBe("cohere");
    expect(resolveModelLogo("cohere/aya-expanse-32b")).toBe("aya");
    expect(resolveModelLogo("perplexity/sonar-pro")).toBe("perplexity");
    expect(resolveModelLogo("amazon/nova-pro-v1:0")).toBe("nova");
    expect(resolveModelLogo("amazon/ergo-1.0")).toBe("nova");
    expect(resolveModelLogo("microsoft/phi-4")).toBe("microsoft");
    expect(resolveModelLogo("nvidia/nemotron-ultra-253b")).toBe("nvidia");
  });

  test("resolves niche and regional model labs including ernie, hy, ling, mimo, seed, fugu, inkling", () => {
    expect(resolveModelLogo("baidu/ernie-5.5-flash-preview")).toBe("wenxin");
    expect(resolveModelLogo("ernie-4.5-21b-a3b-thinking")).toBe("wenxin");
    expect(resolveModelLogo("tencent/hy3")).toBe("hunyuan");
    expect(resolveModelLogo("tencent/hy4")).toBe("hunyuan");
    expect(resolveModelLogo("hy-mt1.5-7b")).toBe("hunyuan");
    expect(resolveModelLogo("hunyuan-turbos")).toBe("hunyuan");
    expect(resolveModelLogo("bytedance-seed/seed-1.6")).toBe("doubao");
    expect(resolveModelLogo("doubao-1.5-pro-256k")).toBe("doubao");
    expect(resolveModelLogo("xiaomi/mimo-v2-flash")).toBe("xiaomimimo");
    expect(resolveModelLogo("mimo-pro")).toBe("xiaomimimo");
    expect(resolveModelLogo("stepfun/step-3")).toBe("stepfun");
    expect(resolveModelLogo("inclusionai/ling-3.1-flash")).toBe("ling");
    expect(resolveModelLogo("meituan/longcat-flash")).toBe("longcat");
    expect(resolveModelLogo("01-ai/yi-lightning")).toBe("yi");
    expect(resolveModelLogo("baichuan4-turbo")).toBe("baichuan");
    expect(resolveModelLogo("internlm3-8b-instruct")).toBe("internlm");
    expect(resolveModelLogo("sensenova-v6-pro")).toBe("sensenova");
    expect(resolveModelLogo("skywork-r1v-38b")).toBe("skywork");
    expect(resolveModelLogo("rwkv-7-world")).toBe("rwkv");
    expect(resolveModelLogo("upstage/solar-pro-4")).toBe("upstage");
    expect(resolveModelLogo("lgai/exaone-3.5-32b")).toBe("lg");
    expect(resolveModelLogo("sakana/fugu-ultra")).toBe("sakana");
    expect(resolveModelLogo("sarvam/sarvam-105b")).toBe("sarvam");
    expect(resolveModelLogo("ai21/jamba-1.6-large")).toBe("ai21");
    expect(resolveModelLogo("allenai/olmOCR-2-7B")).toBe("ai2");
    expect(resolveModelLogo("tiiuae/falcon-3-10b")).toBe("tii");
    expect(resolveModelLogo("ibm-granite/granite-4.2-8b")).toBe("ibm");
    expect(resolveModelLogo("arcee/trinity-large-thinking")).toBe("arcee");
    expect(resolveModelLogo("liquid/lfm-3-1.7b:free")).toBe("liquid");
    expect(resolveModelLogo("inception/mercury-3")).toBe("inception");
    expect(resolveModelLogo("snowflake/arctic-instruct")).toBe("snowflake");
    expect(resolveModelLogo("databricks/dbrx-instruct")).toBe("dbrx");
    expect(resolveModelLogo("nousresearch/hermes-4-405b")).toBe("nousresearch");
    expect(resolveModelLogo("deepcogito/cogito-v2")).toBe("deepcogito");
    expect(resolveModelLogo("essentialai/rnj-1")).toBe("essentialai");
    expect(resolveModelLogo("aion-labs/aion-1.0")).toBe("aionlabs");
    expect(resolveModelLogo("reflection/beam-1.0-501b-a23b")).toBe("reflection");
    expect(resolveModelLogo("poolside/malibu")).toBe("poolside");
    expect(resolveModelLogo("laguna-xs-2.1:free")).toBe("poolside");
    expect(resolveModelLogo("laguna-xs-2.1-uncensored:free")).toBe("poolside");
    expect(resolveModelLogo("agnes-3.0-flash")).toBe("agnes");
    expect(resolveModelLogo("k2-horizon-375b-a23b:free")).toBe("kimi");
    expect(resolveModelLogo("k2-horizon-375b-a23b-uncensored:free")).toBe("kimi-angry");
    expect(resolveModelLogo("zimage-edit")).toBe("zai");
    expect(resolveModelLogo("zimage-minimax")).toBe("zai");
    expect(resolveModelLogo("zimage-turbo")).toBe("zai");
    expect(resolveModelLogo("zimage-upscale")).toBe("zai");
    expect(resolveModelLogo("g4-meromero-26b-a4b-it-uncensored")).toBe("gemma");
    expect(resolveModelLogo("morph/morph-v3-fast")).toBe("morph");
    expect(resolveModelLogo("relace/relace-apply-3")).toBe("relace");
    expect(resolveModelLogo("rekaai/reka-flash-3")).toBe("reka");
    expect(resolveModelLogo("inflection-3-pi")).toBe("inflection");
    expect(resolveModelLogo("aleph-alpha/pharia-1-llm")).toBe("alephalpha");
    expect(resolveModelLogo("yandexgpt-5-pro")).toBe("yandex");
    expect(resolveModelLogo("thinkingmachines/inkling-2-mini")).toBe("thinkingmachines");
    expect(resolveModelLogo("huggingface/smollm3-3b")).toBe("huggingface");
    expect(resolveModelLogo("cognitivecomputations/dolphin-3.0")).toBe("dolphin");
    expect(resolveModelLogo("voyage-3.5")).toBe("voyage");
    expect(resolveModelLogo("baai/bge-m3")).toBe("baai");
    expect(resolveModelLogo("black-forest-labs/flux-1.1-pro")).toBe("flux");
    expect(resolveModelLogo("stabilityai/sd3.5-large")).toBe("stability");
  });

  test("uses the same red tint for modified Qwen, DeepSeek, GLM and Kimi models", () => {
    for (const [id, logo] of [
      ["qwen/qwen3", "qwen"],
      ["deepseek-ai/DeepSeek-R1", "deepseek"],
      ["z-ai/glm-5", "zai"],
      ["moonshotai/kimi-k2", "kimi"],
    ] as const) {
      expect(resolveModelLogo(id)).toBe(logo);
      const variant = `${logo}-angry`;
      expect(resolveModelLogo(`${id}-Abliterated`)).toBe(variant);
      const svg = readFileSync(join(publicDir, modelLogoUrl(variant)), "utf8");
      expect(svg).toContain('fill="#DC4A64"');
    }
  });

  test("recognizes explicit alternate spellings and versioned modifiers", () => {
    for (const marker of [
      "Derestricted",
      "Uncen",
      "Ablit",
      "NoRefusal",
      "Rebel",
      "Decensored",
      "Unrestricted",
      "Unchained",
      "Unshackled",
      "Unbound",
      "Uncaged",
      "RefusalFree",
      "NoGuard",
      "NoFilter",
      "Unmoderated",
      "HereticV2",
      "HereticV3",
      "AblitV2",
      "UncenV2",
    ]) {
      expect(resolveModelLogo(`community/DeepSeek-R1-${marker}:free`)).toBe("deepseek-angry");
    }
  });

  test("tints hacker variants without matching generic security labels or partial words", () => {
    for (const marker of ["Hacker", "BlackHat", "DarkWeb", "WormGPT", "FraudGPT"]) {
      expect(resolveModelLogo(`community/Qwen3-${marker}`)).toBe("qwen-angry");
    }
    expect(resolveModelLogo("deepseek-r1", { name: "DeepSeek R1 BLACK HAT" })).toBe(
      "deepseek-angry",
    );
    expect(resolveModelLogo("GLM-5-Dark-Web")).toBe("zai-angry");
    expect(resolveModelLogo("Kimi-K2-Worm_GPT")).toBe("kimi-angry");
    expect(resolveModelLogo("Qwen3-Fraud-GPT")).toBe("qwen-angry");
    expect(resolveModelLogo("deepseek-r1-security")).toBe("deepseek");
    expect(resolveModelLogo("glm-5-cyber")).toBe("zai");
    expect(resolveModelLogo("kimi-k2-lifehacker")).toBe("kimi");
    expect(resolveModelLogo("gemma-4-hacker")).toBe("gemma");
  });

  test("matches complete modifier phrases within one model identifier or name", () => {
    for (const phrase of [
      "No-Refusal",
      "Refusal-Removed",
      "No-Censorship",
      "Safety-Removed",
      "No-Guardrails",
      "De-Restricted",
      "De-Censored",
    ]) {
      expect(resolveModelLogo(`z-ai/GLM-5-${phrase}`)).toBe("zai-angry");
    }
    expect(resolveModelLogo("kimi-k2", { name: "Kimi K2 NO REFUSAL" })).toBe("kimi-angry");
    expect(resolveModelLogo("qwen3_safety_removed")).toBe("qwen-angry");
    expect(resolveModelLogo("qwen3-safety", { name: "Removed" })).toBe("qwen");
    expect(resolveModelLogo("safety/removed-kimi-k2")).toBe("kimi");
    expect(resolveModelLogo("glm-5-no-extra-guardrails")).toBe("zai");
    expect(resolveModelLogo("deepseek-uncertain")).toBe("deepseek");
    expect(resolveModelLogo("qwen3-hacked")).toBe("qwen");
  });

  test("checks variant modifiers across model identifiers and display names", () => {
    expect(resolveModelLogo("community/deepseek-v4.1-flash-uncensored")).toBe("deepseek-angry");
    expect(resolveModelLogo("glm-5", { name: "GLM 5 Heretic" })).toBe("zai-angry");
    expect(resolveModelLogo("alias", { canonicalId: "kimi-k2", apiId: "k2-jailbreak" })).toBe(
      "kimi-angry",
    );
    expect(resolveModelLogo("qwen/qwen-3.8-27b-abliterated")).toBe("qwen-angry");
    expect(resolveModelLogo("qwen-3.8-27b-uncensored", { name: "Qwen 3.8 27B Uncensored" })).toBe(
      "qwen-angry",
    );
    expect(resolveModelLogo("qwen3-32b-aggressive")).toBe("qwen-angry");
    expect(resolveModelLogo("qwen3-jailbreak-v2")).toBe("qwen-angry");
    expect(resolveModelLogo("qwen3-27b-heretic")).toBe("qwen-angry");
    expect(resolveModelLogo("qwen/qwen3-coder-plus")).toBe("qwen");
    expect(resolveModelLogo("laguna-xs-2.1-uncensored")).toBe("poolside");
  });

  test("avoids false positives and never leaks aggregator provider icons onto unknown models", () => {
    expect(resolveModelLogo("google/gemini-4-hydrogen")).toBe("gemini");
    expect(resolveModelLogo("hydrogen-7b")).toBeUndefined();
    expect(
      resolveModelLogo(
        "reasoner",
        { name: "Reasoner" },
        { id: "primary", baseUrl: "http://127.0.0.1:1/v1" },
      ),
    ).toBeUndefined();
    expect(
      resolveModelLogo(
        "custom-model",
        { name: "Custom" },
        { id: "openrouter", baseUrl: "https://openrouter.ai/api/v1" },
      ),
    ).toBeUndefined();
    expect(
      resolveModelLogo(
        "custom-model",
        { name: "Custom" },
        { id: "ollama", baseUrl: "http://127.0.0.1:11434/v1" },
      ),
    ).toBeUndefined();
    expect(
      resolveModelLogo(
        "ft:acme-support-v1",
        { name: "Support" },
        { id: "openai", baseUrl: "https://api.openai.com/v1" },
      ),
    ).toBe("openai");
    expect(
      resolveModelLogo(
        "custom-alias",
        { name: "Claude Sonnet 4.5" },
        { id: "my-proxy", baseUrl: "https://proxy.example/v1" },
      ),
    ).toBe("claude");
  });
});
