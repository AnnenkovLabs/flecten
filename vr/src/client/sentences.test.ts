import { expect, test } from "bun:test";
import { createSentences, speakable } from "./sentences";

test("drops tags, code and addresses", () => {
  const text = speakable(
    "<summary><p>Done. See <a href='https://x.dev'>https://x.dev</a></p><pre>rm -rf /</pre></summary>\n\n```ts\nsecret()\n```\nThe [shop](https://shop.dev) is **fast** now.",
  );
  expect(text).toBe("Done. See\nThe shop is fast now.");
});

test("gives a sentence as soon as it is complete, never cutting a number", () => {
  const sentences = createSentences();
  expect(sentences.push("It takes 3.")).toEqual([]);
  expect(sentences.push("5 seconds. ")).toEqual(["It takes 3.5 seconds."]);
  expect(sentences.push("Then it")).toEqual([]);
  expect(sentences.finish()).toEqual(["Then it"]);
});

test("a restarted stream does not repeat what was said", () => {
  const sentences = createSentences();
  expect(sentences.push("I fixed it. Now")).toEqual(["I fixed it."]);
  sentences.reset();
  expect(sentences.push("I fixed it. Now it works. ")).toEqual(["Now it works."]);
});

test("speaks a message that was never streamed", () => {
  expect(createSentences().finish("One. Two.")).toEqual(["One.", "Two."]);
});
