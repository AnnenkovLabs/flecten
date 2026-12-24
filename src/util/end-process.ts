/** Resolves once the process has ended: until then Windows keeps the folder it works in busy. */
export async function endProcess(process: Bun.Subprocess): Promise<void> {
  process.kill();
  const timer = setTimeout(() => process.kill("SIGKILL"), 2_000);
  await process.exited;
  clearTimeout(timer);
}
