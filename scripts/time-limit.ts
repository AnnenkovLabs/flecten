// time-limit.ts <minutes> <command...>: runs the command and stops it when it takes longer. Neither
// `cargo test` nor its tests have a limit, so one that hangs would hold a CI job to its very end.
const [minutes, ...command] = process.argv.slice(2);
const child = Bun.spawn(command, { stdin: "inherit", stdout: "inherit", stderr: "inherit" });
const timer = setTimeout(() => {
  console.error(`Stopped after ${minutes} minutes: ${command.join(" ")}`);
  child.kill("SIGKILL");
}, Number(minutes) * 60_000);
const code = await child.exited;
clearTimeout(timer);
process.exit(code);
