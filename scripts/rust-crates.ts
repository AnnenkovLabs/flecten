// The crates.io packages inside flecten-agent, from `cargo metadata`, and their licence texts.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { rustTargetTriple } from "./rust-target";

interface Package {
  id: string;
  name: string;
  version: string;
  license: string | null;
  license_file: string | null;
  authors: string[];
  repository: string | null;
  manifest_path: string;
  source: string | null;
}

interface Metadata {
  packages: Package[];
  resolve: {
    nodes: { id: string; deps: { pkg: string; dep_kinds: { kind: string | null }[] }[] }[];
  };
}

export interface RustCrate {
  name: string;
  version: string;
  license?: string | undefined;
  licenseFile?: string | null;
  authors: string[];
  repository: string | null;
  /** Its folder in the registry. */
  dir: string;
}

const RELEASES: [NodeJS.Platform, string][] = [
  ["linux", "x64"],
  ["linux", "arm64"],
  ["darwin", "x64"],
  ["darwin", "arm64"],
  ["win32", "x64"],
];

/** What the agent of any release links, sorted by name. Fetches crates that are not in the registry yet. */
export function rustCrates(rootDir: string): RustCrate[] {
  const run = Bun.spawnSync(
    [
      ...["cargo", "metadata", "--locked", "--format-version", "1"],
      ...RELEASES.flatMap(([os, arch]) => ["--filter-platform", rustTargetTriple(os, arch) ?? ""]),
    ],
    { cwd: rootDir, stdout: "pipe", stderr: "pipe" },
  );
  if (!run.success) throw new Error(`cargo metadata failed: ${run.stderr.toString().trim()}`);
  const { packages, resolve } = JSON.parse(run.stdout.toString()) as Metadata;
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]));
  const linked = new Set(packages.filter(({ name }) => name === "fl-agent").map(({ id }) => id));
  if (linked.size === 0) throw new Error("fl-agent is not in the workspace");
  // A Set also gives what is added to it while it is read.
  for (const id of linked) {
    for (const { pkg, dep_kinds } of nodes.get(id)?.deps ?? []) {
      if (dep_kinds.some(({ kind }) => kind === null)) linked.add(pkg);
    }
  }
  return packages
    .filter(({ id, source }) => source !== null && linked.has(id))
    .map(({ name, version, license, license_file, authors, repository, manifest_path }) => ({
      name,
      version,
      // Older crates write a slash for "or".
      license: license
        ?.split("/")
        .map((id) => id.trim())
        .join(" OR "),
      licenseFile: license_file,
      authors,
      repository,
      dir: dirname(manifest_path),
    }))
    .sort((a, b) => (`${a.name}@${a.version}` < `${b.name}@${b.version}` ? -1 : 1));
}

const LICENSE_NAMES = ["license", "licence", "copying", "copyright", "notice", "unlicense"];

function licenseTexts({ dir, licenseFile }: RustCrate): string[] {
  const named = readdirSync(dir).filter((file) =>
    LICENSE_NAMES.some((name) => file.toLowerCase().startsWith(name)),
  );
  const files = new Set(named.map((file) => join(dir, file)));
  if (licenseFile) files.add(join(dir, licenseFile));
  return [...files]
    .flatMap((file) =>
      statSync(file).isDirectory() ? readdirSync(file).map((name) => join(file, name)) : [file],
    )
    .filter((file) => existsSync(file))
    .map((file) => readFileSync(file, "utf8").replaceAll("\r\n", "\n").trim());
}

const mit = (holders: string) => `MIT License

Copyright (c) ${holders}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;

/** The texts of one crate. A crate of a larger project often leaves its file in the repository. */
function textsOf(crate: RustCrate, crates: RustCrate[]): string[] {
  const own = licenseTexts(crate);
  if (own.length > 0) return own;
  const sibling = crates
    .filter(({ repository }) => repository !== null && repository === crate.repository)
    .map(licenseTexts)
    .find((texts) => texts.length > 0);
  if (sibling) return sibling;
  if (crate.license?.split(" OR ").includes("MIT"))
    return [mit(crate.authors.join(", ") || `the authors of ${crate.name}`)];
  throw new Error(`${crate.name} ${crate.version} (${crate.license}) comes without a licence text`);
}

/** Every licence text once, under the crates that it covers. */
export function rustNotices(crates: RustCrate[]): string {
  const groups = new Map<string, { text: string; names: Set<string> }>();
  for (const crate of crates) {
    for (const text of textsOf(crate, crates)) {
      const key = text.split(/\s+/).join(" ");
      const group = groups.get(key) ?? { text, names: new Set<string>() };
      groups.set(key, group);
      group.names.add(`${crate.name} ${crate.version}`);
    }
  }
  const list = crates.map(
    ({ name, version, license, repository }) =>
      `- ${name} ${version}: ${license ?? "see its text"}${repository ? `, ${repository}` : ""}`,
  );
  const texts = [...groups.values()].map(
    ({ text, names }) => `### ${[...names].join(", ")}\n\n\`\`\`\`text\n${text}\n\`\`\`\``,
  );
  return `## Rust crates in flecten-agent\n\n${list.join("\n")}\n\n${texts.join("\n\n")}\n`;
}
