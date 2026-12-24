// Stands in for the Python that runs `speech-worker.py`: one JSON line in, a header and a WAV out.
const args = process.argv.slice(2);
const home = args[args.indexOf("--home") + 1];
const WAV = Buffer.from(
  "524946462600000057415645666d7420100000000100010044ac0000885801000200100064617461020000000000",
  "hex",
);
if (args.includes("check")) {
  console.log(JSON.stringify({ ready: true, message: "Fixture model ready" }));
} else {
  const output = Bun.stdout.writer();
  for await (const line of console) {
    const request = JSON.parse(line) as { type: string; text?: string };
    if (request.type === "warm") {
      output.write('{"ready":true}\n');
    } else {
      await Bun.write(`${home}/spoke.json`, JSON.stringify({ pid: process.pid, request }));
      if (request.text === "wait") await Bun.sleep(30_000);
      output.write(`${JSON.stringify({ bytes: WAV.length })}\n`);
      output.write(WAV);
    }
    await output.flush();
  }
}

export {};
