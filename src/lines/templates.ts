import { basename } from "node:path";
import { z } from "zod";
import business from "../../prompts/lines/templates/business.md" with { type: "text" };
import github from "../../prompts/lines/templates/github.md" with { type: "text" };
import personal from "../../prompts/lines/templates/personal.md" with { type: "text" };
import { LinesLineCreateSchema, LinesWatchSchema } from "../../shared/lines";
import { splitPage } from "../atlas/frontmatter";
import type { Line } from "./line";

const Template = LinesLineCreateSchema.pick({ name: true, shape: true, role: true }).extend({
  watches: LinesWatchSchema.pick({
    title: true,
    when: true,
    instruction: true,
    news: true,
  }).array(),
});
export const templates = Object.entries({ github, business, personal }).map(([id, text]) => {
  const { fields, body } = splitPage(text);
  return { id, ...Template.parse({ ...fields, role: body.trim() }) };
});

export function creation(raw: unknown) {
  const input = LinesLineCreateSchema.extend({
    template: z.string().optional(),
    role: z.string().optional(),
    shape: LinesLineCreateSchema.shape.shape.removeDefault().optional(),
  }).parse(raw);
  const template = templates.find((t) => t.id === input.template);
  if (input.template && !template) throw new Error("Unknown template.");
  const { name, projects } = input;
  const data = LinesLineCreateSchema.parse({
    name,
    projects,
    shape: input.shape ?? template?.shape,
    role: input.role ?? template?.role,
  });
  return { data, template };
}

/** A line from the GitHub template works on GitHub from its first start. */
export const lineFields = (template: (typeof templates)[number] | undefined) =>
  template?.id === "github" ? { template: "github", github: true } : {};

export async function install(line: Line, template: (typeof templates)[number]) {
  const projects = line.book.line.projects?.map((p) => basename(p)).join(", ") ?? "all projects";
  for (const watch of template.watches)
    await line.watches.save({
      ...watch,
      instruction: `Projects: ${projects}. ${watch.instruction}`,
    });
}
