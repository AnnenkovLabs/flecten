// Builds every Rust test, then runs each binary with a limit of its own.
import { dirname } from "node:path";
const limit = 200_000;
const build = Bun.spawn(["cargo", "test", "--workspace", "--no-run", "--message-format=json-render-diagnostics"], { stdout: "pipe", stderr: "inherit" });
const text = await new Response(build.stdout).text();
if ((await build.exited) !== 0) process.exit(1);
const found = text.split("\n").filter((l) => l.startsWith("{")).map((l) => JSON.parse(l)).filter((m) => m.reason === "compiler-artifact" && m.executable && m.profile.test);
console.log(`built ${found.length} at ${performance.now() | 0} ms`);
let bad = 0;
for (const m of found) {
  const at = performance.now();
  const child = Bun.spawn([m.executable], { cwd: dirname(m.manifest_path), stdout: "pipe", stderr: "pipe", env: { ...process.env, RUST_BACKTRACE: "0" } });
  const out = new Response(child.stdout).text(); const err = new Response(child.stderr).text();
  const ended = await Promise.race([child.exited, Bun.sleep(limit).then(() => "hung" as const)]);
  if (ended === "hung") {
    if (process.platform === "win32") Bun.spawnSync(["taskkill", "/T", "/F", "/PID", String(child.pid)]); else child.kill("SIGKILL");
  }
  const say = await Promise.race([out, Bun.sleep(5000).then(() => "")]); const er = await Promise.race([err, Bun.sleep(1000).then(() => "")]);
  const name = `${m.package_id.split("/").pop()} ${m.target.name}`;
  if (ended === 0) console.log(`OK ${name} ${(performance.now() - at) | 0} ms`);
  else { bad++; console.log(`BAD ${name} exit ${ended} ${(performance.now() - at) | 0} ms\n${say}\n${er.slice(-6000)}\nENDBAD`); }
}
console.log(`${bad} bad`); process.exit(bad ? 1 : 0);
