import { afterEach, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { voiceService } from "../../src/app/voice";
import { resolvePythonCommand, speechCommand } from "../../src/app/voice/synthesis";
import { HarnessConfigSchema } from "../../src/config/schema";

const cleanups: (() => unknown)[] = [];
const previousHome = process.env.FLECTEN_VOICE_HOME;
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
  if (previousHome === undefined) delete process.env.FLECTEN_VOICE_HOME;
  else process.env.FLECTEN_VOICE_HOME = previousHome;
});

async function voiceHome() {
  const home = await mkdtemp(join(tmpdir(), "flecten-speech-"));
  cleanups.push(() => rm(home, { recursive: true, force: true }));
  process.env.FLECTEN_VOICE_HOME = home;
  return home;
}

const spoken = (text = "Hello.") => ({ id: crypto.randomUUID(), text, language: "en-GB" });

test("spoken answers come from one warm process and a canceled one is replaced", async () => {
  if (process.platform === "win32") return; // Executable fixture uses a POSIX shebang.
  const home = await voiceHome();
  const config = HarnessConfigSchema.parse({ voice: { speech: { engine: "supertonic" } } });
  const voice = voiceService(() => config);
  cleanups.push(() => voice.dispose());
  expect(await voice.speechStatus()).toMatchObject({ engine: "supertonic", ready: false });

  const python = join(home, "runtimes/supertonic/bin/python");
  await mkdir(dirname(python), { recursive: true });
  await Bun.write(
    python,
    `#!${process.execPath}\nimport ${JSON.stringify(resolve("tests/fixtures/speech-runtime.ts"))};\n`,
  );
  await chmod(python, 0o755);
  expect(await voice.speechStatus()).toMatchObject({ ready: true });

  const spoke = async () => JSON.parse(await readFile(join(home, "spoke.json"), "utf8"));
  voice.warm();
  expect(await voice.speak(spoken())).toMatchObject({ sampleRate: 44_100 });
  const first = await spoke();
  expect(first.request).toMatchObject({ text: "Hello.", language: "en", voice: "F1" });
  await voice.speak(spoken("Again."));
  expect((await spoke()).pid).toBe(first.pid);

  const slow = spoken("wait");
  const result = voice.speak(slow).then(
    () => "resolved",
    () => "canceled",
  );
  while ((await spoke()).request.text !== "wait") await Bun.sleep(5);
  voice.cancel(slow.id);
  expect(await result).toBe("canceled");
  expect(() => process.kill(first.pid, 0)).toThrow();
  await voice.speak(spoken());
  expect((await spoke()).pid).not.toBe(first.pid);
});

test("speech is off until it is chosen", async () => {
  const voice = voiceService(() => HarnessConfigSchema.parse({}));
  cleanups.push(() => voice.dispose());
  await expect(voice.speak(spoken())).rejects.toThrow("off");
});

test("prepares Supertonic by downloading the model only when it is missing", async () => {
  const home = await voiceHome();
  const module = join(home, "supertonic");
  await mkdir(module);
  await Bun.write(join(module, "__init__.py"), "");
  await Bun.write(
    join(module, "loader.py"),
    `from pathlib import Path

ONNX_MODULES = (
    "onnx/duration_predictor.onnx", "onnx/text_encoder.onnx",
    "onnx/vector_estimator.onnx", "onnx/vocoder.onnx",
)

def has_all_onnx_modules(model_dir):
    return all((model_dir / name).is_file() for name in ONNX_MODULES)

def download_model(model_dir, model_name=None):
    model_dir = Path(model_dir)
    for name in (*ONNX_MODULES, "onnx/tts.json", "onnx/unicode_indexer.json", "voice_styles/F1.json"):
        file = model_dir / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.touch()
    with (Path(__file__).parent / "downloads").open("a") as calls:
        calls.write(model_name)
`,
  );
  const [, ...args] = speechCommand("prepare", "F1");
  const prepare = () => {
    const result = Bun.spawnSync([...resolvePythonCommand("python3"), "-S", ...args], {
      cwd: home,
    });
    expect(result.exitCode).toBe(0);
    return JSON.parse(result.stdout.toString());
  };

  const installed = prepare();
  expect(installed).toMatchObject({ ready: true });
  expect(prepare()).toEqual(installed);
  expect(await readFile(join(module, "downloads"), "utf8")).toBe("supertonic-3");
});

test("skips the Windows Store python3 stub and falls back to python or py -3", () => {
  const found = (paths: Record<string, string>) =>
    resolvePythonCommand("python3", { platform: "win32", which: (name) => paths[name] ?? null });
  expect(
    found({
      python3: "C:\\Users\\alex\\AppData\\Local\\Microsoft\\WindowsApps\\python3.exe",
      python: "C:\\Python312\\python.exe",
    }),
  ).toEqual(["C:\\Python312\\python.exe"]);
  expect(found({ py: "C:\\Windows\\py.exe" })).toEqual(["C:\\Windows\\py.exe", "-3"]);
});
