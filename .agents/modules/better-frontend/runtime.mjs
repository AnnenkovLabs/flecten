import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { contrast } from "./scripts/contrast.mjs";

// Each step names only what it adds, so walking a kind of work never repeats a guide.
const PACKS = {
  site: {
    plan: ["direction", "sections"],
    build: ["layout", "typography", "color", "imagery", "writing"],
    motion: ["motion", "scenes"],
    finish: ["worn", "polish", "finish"],
  },
  app: {
    plan: ["controls", "layout"],
    build: ["typography", "color", "surfaces", "states", "accessibility", "writing"],
    motion: ["motion"],
    finish: ["worn", "finish"],
  },
  component: {
    plan: ["controls"],
    build: ["surfaces", "states", "accessibility"],
    motion: ["motion"],
    finish: ["finish"],
  },
  review: {
    plan: ["review", "worn"],
    build: ["controls", "states", "accessibility"],
    motion: ["motion"],
    finish: ["finish"],
  },
};
const TOPICS = [
  ...new Set([...Object.values(PACKS).flatMap((steps) => Object.values(steps).flat()), "data", "effects", "existing"]),
];
const HAND = 3;

export default ({ server, z, moduleRoot }) => {
  const text = (value) => ({ content: [{ type: "text", text: value }] });

  server.registerTool(
    "guides",
    {
      description:
        "Load the Better Frontend guides for the step you are entering. Pass work and step, topics, or both. Call once per step, and again after a compaction.",
      inputSchema: z
        .object({
          work: z.enum(Object.keys(PACKS)).optional().describe("Kind of work"),
          step: z.enum(Object.keys(PACKS.site)).optional().describe("Step you are entering"),
          topics: z.array(z.enum(TOPICS)).max(6).optional().describe("Single guides to add"),
        })
        .refine((input) => Boolean(input.work) === Boolean(input.step), "Pass work and step together")
        .refine((input) => input.work || input.topics?.length, "Pass work and step, or topics"),
    },
    async ({ work, step, topics = [] }) => {
      const names = [...new Set([...(work ? PACKS[work][step] : []), ...topics])];
      const guides = await Promise.all(
        names.map((name) => readFile(join(moduleRoot, "guides", `${name}.md`), "utf8")),
      );
      if (names.includes("finish"))
        guides.push(
          `## Script paths\n\n- node "${join(moduleRoot, "scripts/look.mjs")}" <url>\n- node "${join(moduleRoot, "scripts/sweep.mjs")}" <base-url> <route>...`,
        );
      return text(guides.map((guide) => guide.trim()).join("\n\n"));
    },
  );

  server.registerTool(
    "techniques",
    {
      description:
        "Deal three random cards of how people make images by hand: what the technique does and what to look up. Use before the plan of a site that needs its own character.",
      inputSchema: z.object({}),
    },
    async () => {
      const cards = JSON.parse(await readFile(join(moduleRoot, "data/techniques.json"), "utf8"));
      const hand = Array.from({ length: HAND }, () =>
        cards.splice(Math.floor(Math.random() * cards.length), 1),
      ).flat();
      return text(
        [
          "Take the way of making, not the objects. If none fits the subject, deal again or bring your own.",
          ...hand.map((card) => `## ${card.name}\n\n${card.made}\n\nLook up: ${card.look}`),
        ].join("\n\n"),
      );
    },
  );

  server.registerTool(
    "contrast",
    {
      description:
        "Measure WCAG 2 ratio and APCA Lc for colour pairs. Accepts hex, rgb(), hsl() and oklch(). A translucent foreground is blended over the background.",
      inputSchema: z.object({
        pairs: z
          .array(z.object({ foreground: z.string().max(100), background: z.string().max(100) }))
          .min(1)
          .max(50),
      }),
    },
    async ({ pairs }) =>
      text(
        [
          "| Foreground | Background | WCAG 2 | APCA Lc |",
          "| --- | --- | --- | --- |",
          ...pairs.map(({ foreground, background }) => {
            const { ratio, lc } = contrast(foreground, background);
            // Floor, so a failing 4.499 never reads as a passing 4.5.
            return `| ${foreground} | ${background} | ${Math.floor(ratio * 100) / 100} | ${Math.round(lc)} |`;
          }),
        ].join("\n"),
      ),
  );
};
