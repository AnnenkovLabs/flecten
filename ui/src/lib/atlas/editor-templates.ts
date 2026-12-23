// Ready structures for an empty page: ordinary Markdown a person would keep.
import { i18n, t } from "../i18n.svelte";

export type Template = "todo" | "plan" | "meeting";

/** The text of the template and the place in it to fill in first. */
export function template(kind: Template) {
  const h = (title: string) => `## ${title}\n\n`;
  let parts: [before: string, after: string];
  if (kind === "todo") parts = [`${h(t("To do"))}- [ ] `, `\n- [ ] \n\n${h(t("Later"))}- [ ] `];
  else if (kind === "plan") parts = [h(t("Goal")), `\n\n${h(t("Steps"))}1. \n\n${h(t("Risks"))}- `];
  else {
    const today = new Date().toLocaleDateString(i18n.locale, { day: "numeric", month: "long" });
    parts = [
      `${h(t("Date and people"))}${today}, `,
      `\n\n${h(t("Decisions"))}- \n\n${h(t("To do"))}- [ ] `,
    ];
  }
  return { text: parts[0] + parts[1], caret: parts[0].length };
}
