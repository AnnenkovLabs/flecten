import type { Host } from "./host";

/** Windows data protection of the signed-in user. Values travel through stdin and stdout. */
export async function dpapi(
  host: Host,
  way: "Protect" | "Unprotect",
  data: Buffer,
  signal: AbortSignal,
): Promise<Buffer | undefined> {
  const script =
    "Add-Type -AssemblyName System.Security; [Convert]::ToBase64String(" +
    `[Security.Cryptography.ProtectedData]::${way}(` +
    "[Convert]::FromBase64String([Console]::In.ReadLine()), $null, 'CurrentUser'))";
  const output = await host.run(
    "powershell.exe",
    ["-NoProfile", "-NonInteractive", "-Command", script],
    { signal, timeoutMs: 30_000, input: `${data.toString("base64")}\n` },
  );
  return output ? Buffer.from(output.trim(), "base64") : undefined;
}
