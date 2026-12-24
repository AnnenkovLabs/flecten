// Stands in for `--voice-host`. Real engines are exercised by the optional local voice smoke test.
const args = process.argv.slice(2);
if (args.length === 1) {
  console.log(
    JSON.stringify({
      devices: [{ name: "Fixture GPU", kind: "vulkan", memory: 8_500_000_000, type: 1 }],
    }),
  );
} else {
  let input = Buffer.alloc(0);
  let answers = 0;
  for await (const chunk of Bun.stdin.stream()) {
    input = Buffer.concat([input, chunk]);
    while (input.length >= 4 && input.length >= 4 + input.readUInt32LE(0)) {
      const size = input.readUInt32LE(0);
      const audio = input.subarray(4, 4 + size);
      input = input.subarray(4 + size);
      await Bun.write(
        `${process.env.FLECTEN_VOICE_HOME}/started.json`,
        JSON.stringify({
          pid: process.pid,
          args,
          audio: [...audio],
          answers: ++answers,
          backends: process.env.TRANSCRIBE_BACKENDS ?? "",
        }),
      );
      if (audio[0] === 0) await Bun.sleep(30_000);
      // A card without free memory fails; the processor does not.
      if (audio[0] === 9 && !process.env.TRANSCRIBE_BACKENDS) process.exit(1);
      console.log(JSON.stringify({ text: "Локальная диктовка." }));
    }
  }
}

export {};
