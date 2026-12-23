const {
  closeSync,
  fsyncSync,
  mkdirSync,
  openSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} = require("node:fs");
const { basename, dirname, isAbsolute, join, resolve } = require("node:path");
const { randomUUID } = require("node:crypto");
const { z } = require("zod");

const projectSchema = z.object({
  path: z.string().min(1).refine(isAbsolute),
  name: z.string().min(1),
  trust: z.enum(["unknown", "trusted", "untrusted"]),
  location: z.literal("server").optional(),
  lastOpenedAt: z.string().datetime().optional(),
});
const indexSchema = z.object({
  version: z.literal(1),
  selected: z.string().nullable(),
  projects: z.array(projectSchema),
});
const rawIndexSchema = z.object({
  version: z.literal(1),
  selected: z.unknown().optional(),
  projects: z.array(z.unknown()),
});
const UNSUPPORTED_DIR_SYNC_CODES = new Set(["EINVAL", "ENOTSUP", "EOPNOTSUPP", "ENOSYS", "EROFS"]);

function canonicalProjectPath(path) {
  if (typeof path !== "string" || !isAbsolute(path))
    throw new Error("Project path must be absolute");
  const canonical = realpathSync.native(resolve(path));
  if (!statSync(canonical).isDirectory()) throw new Error("Project path must be a directory");
  return canonical;
}

function sameProjectPath(left, right, platform = process.platform) {
  if (left === right) return true;
  if (typeof left !== "string" || typeof right !== "string") return false;
  if (platform !== "win32") return false;
  const normalize = (value) => {
    const slashed = value.split("\\").join("/").toLowerCase();
    return slashed.length > 3 && slashed.endsWith("/") ? slashed.slice(0, -1) : slashed;
  };
  return normalize(left) === normalize(right);
}

function replaceIndexFile(temp, target) {
  const deadline = Date.now() + 1000;
  for (;;) {
    try {
      renameSync(temp, target);
      return;
    } catch (error) {
      if (
        process.platform !== "win32" ||
        !["EPERM", "EACCES", "EBUSY"].includes(error.code) ||
        Date.now() >= deadline
      )
        throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20);
    }
  }
}

function readProjectIndex(profile) {
  try {
    const raw = JSON.parse(readFileSync(join(profile, "projects.json"), "utf8"));
    const top = rawIndexSchema.parse(raw);
    const projects = [];
    for (const entry of top.projects) {
      const parsed = projectSchema.safeParse(entry);
      if (parsed.success) projects.push(parsed.data);
    }
    const selected =
      typeof top.selected === "string" && isAbsolute(top.selected) ? top.selected : null;
    return { version: 1, selected, projects };
  } catch (error) {
    if (error.code === "ENOENT") return { version: 1, selected: null, projects: [] };
    throw new Error("Cannot read the project index. Restore projects.json from a backup.", {
      cause: error,
    });
  }
}

function saveProjectIndex(profile, index) {
  const parsed = indexSchema.parse(index);
  ensureProfileDirectory(profile);
  const path = join(profile, "projects.json");
  const temp = `${path}.${randomUUID()}.tmp`;
  try {
    writeFileSync(temp, `${JSON.stringify(parsed, null, 2)}\n`, { mode: 0o600, flag: "wx" });
    syncPath(temp, false);
    replaceIndexFile(temp, path);
    syncPath(profile, true);
  } catch (error) {
    rmSync(temp, { force: true });
    throw error;
  }
  return parsed;
}

function ensureProfileDirectory(path) {
  const parent = dirname(path);
  try {
    mkdirSync(path, { mode: 0o700 });
  } catch (error) {
    if (error.code === "EEXIST" && statSync(path).isDirectory()) return;
    if (error.code !== "ENOENT" || parent === path) throw error;
    ensureProfileDirectory(parent);
    ensureProfileDirectory(path);
    return;
  }
  syncPath(path, true);
  syncPath(parent, true);
}

function syncPath(path, directory) {
  try {
    // FlushFileBuffers requires a writable file handle on Windows.
    const handle = openSync(path, directory ? "r" : "r+");
    try {
      try {
        fsyncSync(handle);
      } catch (error) {
        if (directory && process.platform === "win32" && error.code === "EPERM") return;
        if (directory && UNSUPPORTED_DIR_SYNC_CODES.has(error.code)) return;
        throw error;
      }
    } finally {
      closeSync(handle);
    }
  } catch (error) {
    // ponytail: unsupported directory sync keeps file durability; verify names on reopen.
    if (
      directory &&
      ((process.platform === "win32" &&
        ["EISDIR", "EINVAL", "ENOTSUP", "ENOSYS"].includes(error.code)) ||
        UNSUPPORTED_DIR_SYNC_CODES.has(error.code))
    )
      return;
    throw error;
  }
}

function selectProject(profile, path, now = new Date()) {
  const index = readProjectIndex(profile);
  const canonical = path === null ? null : canonicalProjectPath(path);
  if (canonical) {
    const visitedAt = now.toISOString();
    const existing = index.projects.find((project) => sameProjectPath(project.path, canonical));
    if (existing) {
      existing.lastOpenedAt = visitedAt;
    } else {
      index.projects.push({
        path: canonical,
        name: basename(canonical) || canonical,
        trust: "unknown",
        lastOpenedAt: visitedAt,
      });
    }
  }
  index.selected = canonical;
  return saveProjectIndex(profile, index);
}

function removeProject(profile, path) {
  const index = readProjectIndex(profile);
  index.projects = index.projects.filter((project) => !sameProjectPath(project.path, path));
  if (sameProjectPath(index.selected, path)) index.selected = null;
  return saveProjectIndex(profile, index);
}

function setProjectTrust(profile, path, trust) {
  const decision = projectSchema.shape.trust.parse(trust);
  const canonical = canonicalProjectPath(path);
  const index = readProjectIndex(profile);
  const project = index.projects.find((item) => sameProjectPath(item.path, canonical));
  if (project) project.trust = decision;
  else
    index.projects.push({
      path: canonical,
      name: basename(canonical) || canonical,
      trust: decision,
    });
  return saveProjectIndex(profile, index);
}

/** A repository cloned by a Flecten server: trusted, because the person chose its address. */
function addServerProject(profile, path, name) {
  const canonical = canonicalProjectPath(path);
  const index = readProjectIndex(profile);
  index.projects = index.projects.filter((project) => !sameProjectPath(project.path, canonical));
  index.projects.push({ path: canonical, name, trust: "trusted", location: "server" });
  return saveProjectIndex(profile, index);
}

function addProject(profile, path) {
  const canonical = canonicalProjectPath(path);
  const index = readProjectIndex(profile);
  const known = index.projects.find((item) => sameProjectPath(item.path, canonical));
  if (known) return known;
  const project = { path: canonical, name: basename(canonical) || canonical, trust: "unknown" };
  index.projects.push(project);
  saveProjectIndex(profile, index);
  return project;
}

module.exports = {
  addProject,
  addServerProject,
  canonicalProjectPath,
  sameProjectPath,
  readProjectIndex,
  selectProject,
  removeProject,
  setProjectTrust,
};
