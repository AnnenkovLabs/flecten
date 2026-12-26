import { afterEach, expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { cleanupModelAgents, modelAgent } from "../helpers/model-agent";

afterEach(cleanupModelAgents);

test("writes a file, then finishes with the completion signal", async () => {
  const { cwd, model, run } = await modelAgent();
  const write = { path: "hello.txt", content: "hello from flecten\n" };
  model.script.push(
    { text: "Writing the file.", calls: [["write", write]] },
    // Interactive runs end with a closed completion block: the done tool is not offered.
    { text: "Done.\n\n<complete>Created hello.txt.</complete>" },
  );
  expect(await run("create hello.txt")).toMatchObject({ pass: true, stopReason: "done", turns: 2 });
  expect(await readFile(join(cwd, "hello.txt"), "utf8")).toBe("hello from flecten\n");
});
