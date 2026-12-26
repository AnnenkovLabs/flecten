import { checkGlibc } from "./glibc";

// Empty CI secrets must remain absent: electron-builder treats CSC_LINK="" as the project path.
const env = { ...process.env };
for (const key of [
  "CSC_LINK",
  "WIN_CSC_LINK",
  "CSC_KEY_PASSWORD",
  "WIN_CSC_KEY_PASSWORD",
  "APPLE_ID",
  "APPLE_APP_SPECIFIC_PASSWORD",
  "APPLE_TEAM_ID",
]) {
  if (env[key] === "") delete env[key];
}
const cliArgs = process.argv.slice(2);
// An unpacked build of a developer stays on this machine and may need its glibc.
if (process.platform === "linux" && (env.CI || !cliArgs.includes("--dir")))
  for (const name of ["flecten-agent", "flecten-js"]) checkGlibc(`dist/${name}`);
const targetArch = env.FLECTEN_TARGET_ARCH?.trim();
const archArgs =
  targetArch && targetArch !== process.arch && !cliArgs.includes(`--${targetArch}`)
    ? [`--${targetArch}`]
    : [];
const child = Bun.spawn(
  [process.execPath, "x", "--no-install", "electron-builder", ...archArgs, ...cliArgs],
  {
    env,
    stdin: "inherit",
    stdout: "inherit",
    stderr: "inherit",
  },
);
process.exitCode = await child.exited;
