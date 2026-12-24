import { expect, test } from "bun:test";
import { MODEL_NOTES, noteFor } from "../../src/app/chats/notes";

test("every id in models.yaml belongs to one note", () => {
  const ids = MODEL_NOTES.flatMap((note) => note.models);
  expect(new Set(ids).size).toBe(ids.length);
  for (const note of MODEL_NOTES)
    for (const id of note.models) expect(noteFor(id)?.name).toBe(note.name);
});

test("a note follows its model through other spellings of the id", () => {
  for (const id of [
    "anthropic/claude-opus-5-5",
    "claude-opus-5.5",
    "claude-5-5-opus",
    "claude-opus-5-5-high",
  ])
    expect(noteFor(id)?.name).toBe("Claude Opus 5.5");
  expect(noteFor("relay-name", { canonicalId: "openai/gpt-6-sol" })?.name).toBe("GPT Sol");
  expect(noteFor("claude-opus-4-1")).toBeUndefined();
});
