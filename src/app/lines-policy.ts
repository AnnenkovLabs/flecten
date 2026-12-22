import { homedir } from "node:os";
import { activeAccessMode } from "../../shared/access-mode";
import { productEnv } from "../../shared/environment.cjs";
import { readProjectIndex } from "../../shared/project-index.cjs";
import { type HarnessConfig, PermissionsConfigSchema } from "../config/schema";
import { flectenSource } from "../lines/source";
import { type CriticalPathInput, criticalPaths } from "../security/critical-paths";
import { linesRefusal } from "../security/lines-refusal";
import type { LinesPolicy } from "../security/types";
import { isLinesSession } from "./line-origin";

const MAX_PROJECTS = 64;

/**
 * The saved projects, read at most once a second: every tool call of a line asks. A failed read
 * keeps the last list; with none ever read it throws, so the call is refused, not left unprotected.
 */
function savedProjects(profile: string | undefined) {
  let at = 0;
  let paths: string[] | undefined;
  return () => {
    if (!profile) return [];
    if (!paths || Date.now() - at > 1000) {
      try {
        paths = readProjectIndex(profile)
          .projects.map((project) => project.path)
          .slice(0, MAX_PROJECTS);
      } catch (error) {
        if (!paths) throw error;
      }
      at = Date.now();
    }
    return paths;
  };
}

/**
 * Sessions of lines may work in any folder except the critical places of this system. Nothing
 * opens those: not an approval, a mode, a saved grant or an argument. A project in `confirm`
 * mode, or with its external paths denied, keeps today's rules apart from the closed places.
 */
export function linesPolicy(
  config: HarnessConfig,
  owns: LinesPolicy["owns"],
  where: CriticalPathInput = {
    platform: process.platform,
    home: homedir(),
    env: process.env,
    profile: productEnv("PROFILE")?.trim(),
  },
  source?: string,
): LinesPolicy {
  const paths = criticalPaths(where);
  const projects = savedProjects(productEnv("PROFILE")?.trim());
  const mode = activeAccessMode(config);
  const open =
    (mode === "agent" || mode === "full") &&
    (config.permissions ?? PermissionsConfigSchema.parse({})).externalPath !== "deny";
  return {
    owns,
    ...paths,
    projects,
    refuse: linesRefusal(paths, projects, where.platform),
    rules: [
      ...(open ? [{ action: "external_path" as const, policy: "allow" as const }] : []),
      // Its own source is open to reading in every access mode; nothing here opens a write.
      ...(source
        ? ["read", "grep", "glob"].map((tool) => ({
            action: "external_path" as const,
            tool,
            pathPrefix: source,
            policy: "allow" as const,
          }))
        : []),
    ],
  };
}

/** The Lines home runs only lines; in any other folder a task is a line's when its run says so. */
export const linesPolicyOf = (cwd: string, config: HarnessConfig) =>
  linesPolicy(
    config,
    (id) => process.env.FLECTEN_LINES === "1" || isLinesSession(cwd, id),
    undefined,
    // Only the Lines home itself: its conversations and watch runs.
    process.env.FLECTEN_LINES === "1" ? flectenSource() : undefined,
  );
