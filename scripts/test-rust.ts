import { join } from "node:path";

// `cargo test` starts every test program through `runner`, which stops one that hangs.
const runner = [process.execPath, join(import.meta.dir, "time-limit.ts"), "5"];
const config = `target.'cfg(all())'.runner = ${JSON.stringify(runner)}`;
const cargo = Bun.spawn(
  ["cargo", "test", "--workspace", "--no-fail-fast", "--config", config, ...process.argv.slice(2)],
  { stdin: "inherit", stdout: "inherit", stderr: "inherit" },
);
process.exit(await cargo.exited);
