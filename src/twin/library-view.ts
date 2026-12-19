import type { TwinCandidate, TwinSnapshot } from "../../shared/twin";

type Entry = TwinSnapshot["entries"][number];

/** Letters and digits survive, everything else becomes one dash: a name that is safe on every disk. */
export function folderName(value: string): string {
  let name = "";
  for (const char of value.toLowerCase()) {
    const letter = char.toLowerCase() !== char.toUpperCase();
    const digit = char >= "0" && char <= "9";
    if (letter || digit) name += char;
    else if (name && !name.endsWith("-")) name += "-";
  }
  return (name.endsWith("-") ? name.slice(0, -1) : name) || "other";
}

const oneLine = (text: string): string => text.split("\n").join(" ").trim();

function entryFile(entry: Entry): string {
  const section = (title: string, text: string) => (text.trim() ? [`## ${title}`, "", text] : []);
  return `${[
    `# ${oneLine(entry.summary)}`,
    "",
    `- ID: ${entry.id}`,
    `- Layer: ${entry.layer}`,
    `- Area: ${entry.area ? [entry.area.type, entry.area.subtype].filter(Boolean).join(" / ") : "everywhere"}`,
    `- Reaction: ${entry.reaction}, strength ${entry.strength} of 3`,
    `- Situation: ${oneLine(entry.appliesWhen)}`,
    ...(entry.basis.length ? [`- Seen in: ${entry.basis.join(", ")}`] : []),
    "",
    ...section("What the agent did", entry.before),
    ...entry.evidence.flatMap((item) => section("What I said", item.quote)),
    ...section("What it became", entry.after),
    ...section("Notes", entry.content),
  ].join("\n")}\n`;
}

const line = (entry: Entry): string =>
  `- \`${entry.id}\` (${entry.reaction} ${entry.strength}) ${oneLine(entry.summary)}. Situation: ${oneLine(entry.appliesWhen)}`;

function listing(title: string, entries: readonly Entry[]): string {
  const group = (heading: string, layer: Entry["layer"]) => {
    const rows = entries.filter((entry) => entry.layer === layer);
    return rows.length ? [`## ${heading}`, "", ...rows.map(line), ""] : [];
  };
  return `${[
    `# ${title}`,
    "",
    ...group("Rules I stated myself", "rule"),
    ...group("Repeated in different sessions", "pattern"),
    ...group("Single cases", "case"),
    ...group("Older summaries without the work behind them", "hint"),
  ].join("\n")}\n`;
}

/** Rows of the area index: what kinds of work have cases, and how many. */
export function areaIndex(entries: readonly Pick<TwinCandidate, "area">[]): string {
  const counts = new Map<string, Map<string, number>>();
  for (const { area } of entries) {
    if (!area) continue;
    const subtypes = counts.get(area.type) ?? new Map<string, number>();
    const key = area.subtype ?? "";
    subtypes.set(key, (subtypes.get(key) ?? 0) + 1);
    counts.set(area.type, subtypes);
  }
  return [...counts]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([type, subtypes]) => {
      const total = [...subtypes.values()].reduce((sum, count) => sum + count, 0);
      const named = [...subtypes].filter(([name]) => name);
      return `- ${type} (${total})${named.length ? `: ${named.map(([name, count]) => `${name} (${count})`).join(", ")}` : ""}`;
    })
    .join("\n");
}

/** The whole library as plain files, keyed by path relative to its folder. */
export function libraryFiles(entries: readonly Entry[]): Map<string, string> {
  const files = new Map<string, string>();
  const common = entries.filter((entry) => !entry.area);
  files.set(
    "index.md",
    `# Library\n\nFolders are \`<type>/<subtype>\`. Each has an \`index.md\` with one line per entry; \`cases/<id>.md\` holds the full story. \`common.md\` applies everywhere.\n\n${areaIndex(entries)}\n`,
  );
  files.set("common.md", listing("Everywhere", common));
  for (const entry of common) files.set(`cases/${entry.id}.md`, entryFile(entry));
  const folders = new Map<string, { title: string; entries: Entry[] }>();
  for (const entry of entries) {
    if (!entry.area) continue;
    const subtype = entry.area.subtype ?? "general";
    const folder = `${folderName(entry.area.type)}/${folderName(subtype)}`;
    const group = folders.get(folder) ?? { title: `${entry.area.type} / ${subtype}`, entries: [] };
    group.entries.push(entry);
    folders.set(folder, group);
  }
  for (const [folder, group] of folders) {
    files.set(`${folder}/index.md`, listing(group.title, group.entries));
    for (const entry of group.entries)
      files.set(`${folder}/cases/${entry.id}.md`, entryFile(entry));
  }
  return files;
}
