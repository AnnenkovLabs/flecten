import { addComposerText, followDraft } from "./drafts.svelte";
import { VoiceInput } from "./voice-input.svelte";

export interface DraftVoice {
  voice: VoiceInput;
  /** Set while the draft is on screen. */
  editor?: ((transcript: string) => void) | undefined;
}

const voices = new Map<string, DraftVoice>();

/** The dictation of one draft. It outlives the editor that started it, and so does what it kept. */
export function draftVoice(task: string): DraftVoice {
  let held = voices.get(task);
  if (!held) {
    const made = {} as DraftVoice;
    let key = task;
    // A new chat's draft takes another key while its dictation may still run.
    followDraft(task, (to) => {
      voices.delete(key);
      voices.set(to, made);
      key = to;
    });
    made.voice = new VoiceInput({
      insert: (transcript) => {
        if (made.editor) made.editor(transcript);
        else addComposerText(transcript, key);
      },
    });
    voices.set(task, made);
    held = made;
  }
  return held;
}

/** Puts a draft's dictation on screen; the result takes it off again. */
export function showVoice(held: DraftVoice, editor: (transcript: string) => void): () => void {
  held.editor = editor;
  return () => {
    held.editor = undefined;
    held.voice.leave();
  };
}
