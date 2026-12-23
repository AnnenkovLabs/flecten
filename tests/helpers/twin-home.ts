import { afterEach, beforeEach } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// The Twin library belongs to the person, not to a project. No test may read or write the
// developer's own, and no test may see what another one taught.
let home = "";
beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "flecten-twin-home-"));
  process.env.FLECTEN_TWIN_HOME = home;
});
afterEach(() => {
  delete process.env.FLECTEN_TWIN_HOME;
  rmSync(home, { recursive: true, force: true });
});
// Secrets of temporary folders must not stay in the keychain of the person who runs the tests.
process.env.FLECTEN_SECRET_BACKEND ??= "file";
