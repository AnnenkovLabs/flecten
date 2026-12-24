// Transport fixture only. Real engines are exercised by the optional local voice smoke test.
const args = process.argv.slice(2);
const home = args[args.indexOf("--home") + 1];
if (!home) throw new Error("Missing voice home");
if (args.includes("check")) {
  console.log(JSON.stringify({ ready: true, message: "Fixture model ready" }));
} else if (args.includes("serve")) {
  let data = Buffer.alloc(0);
  type RequestHeader = { type: string; bytes: number };
  let request: RequestHeader | undefined;
  const output = Bun.stdout.writer();
  for await (const chunk of Bun.stdin.stream()) {
    data = Buffer.concat([data, chunk]);
    while (data.length) {
      if (!request) {
        const newline = data.indexOf(10);
        if (newline < 0) break;
        request = JSON.parse(data.subarray(0, newline).toString()) as RequestHeader;
        data = data.subarray(newline + 1);
      }
      if (data.length < request.bytes) break;
      const audio = data.subarray(0, request.bytes);
      data = data.subarray(request.bytes);
      if (request.type === "warm") {
        output.write('{"ready":true}\n');
      } else {
        await Bun.write(
          `${home}/${request.type === "speak" ? "spoke" : "started"}.json`,
          JSON.stringify({ pid: process.pid, args, request, audio: [...audio] }),
        );
        if (request.type === "transcribe") {
          if (audio[0] === 0) await Bun.sleep(30_000);
          output.write(`${JSON.stringify({ text: "Локальная диктовка." })}\n`);
        } else {
          const wav = Buffer.from(
            "524946462600000057415645666d7420100000000100010044ac0000885801000200100064617461020000000000",
            "hex",
          );
          output.write(`${JSON.stringify({ bytes: wav.length })}\n`);
          output.write(wav);
        }
      }
      await output.flush();
      request = undefined;
    }
  }
} else {
  throw new Error("Unexpected fixture command");
}

export {};
