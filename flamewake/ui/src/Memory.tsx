// Memory: a plain list of sentences, edited in place. "Забыть" burns the line away and can be undone for five seconds.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { send, setSetting, useStore } from "./core";
import { Plus } from "./icons";
import { Words } from "./ui";
import { NotesLink } from "./Settings";
import { useWords } from "./words";

const GRAVE_MS = 5000;
interface Grave { id: number; text: string }
let graveId = 0;

export function Note({ text, onForget, bud }: { text: string; onForget: (t: string) => void; bud?: boolean }) {
  const w = useWords();
  const [value, setValue] = useState(text);
  const [burning, setBurning] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => setValue(text), [text]);
  useLayoutEffect(() => {
    const a = area.current;
    if (a) { a.style.height = "0"; a.style.height = a.scrollHeight + "px"; }
  }, [value]);
  const commit = () => {
    const v = value.trim();
    if (v === text) return;
    if (!v) { burn(); return; }
    send({ type: "note", old: text, new: v });
  };
  const burn = () => {
    setBurning(true);
    window.setTimeout(() => { send({ type: "note", old: text, new: "" }); onForget(text); }, 400);
  };
  const key = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); area.current?.blur(); }
    else if (e.key === "Escape") { e.stopPropagation(); setValue(text); area.current?.blur(); }
  };
  return (
    <li className={"note" + (burning ? " burn" : "") + (bud ? " bud" : "")}>
      <textarea ref={area} rows={1} value={value} aria-label={w.memory.edit} spellCheck={false} onChange={(e) => setValue(e.target.value)} onBlur={commit} onKeyDown={key} readOnly={burning} />
      <button type="button" className="forget" onClick={burn} disabled={burning}>{w.memory.forget}</button>
    </li>
  );
}

function Graves({ graves, drop }: { graves: Grave[]; drop: (id: number) => void }) {
  const w = useWords();
  return (
    <ul className="graves" aria-live="polite">
      {graves.map((g) => (
        <Grave key={g.id} g={g} w={w.memory} drop={drop} />
      ))}
    </ul>
  );
}

function Grave({ g, w, drop }: { g: Grave; w: ReturnType<typeof useWords>["memory"]; drop: (id: number) => void }) {
  useEffect(() => {
    const t = window.setTimeout(() => drop(g.id), GRAVE_MS);
    return () => window.clearTimeout(t);
  }, [g.id, drop]);
  return (
    <li className="grave">
      <span className="grave-text">{w.forgot} <q>{g.text}</q></span>
      <button type="button" onClick={() => { send({ type: "note", old: "", new: g.text }); drop(g.id); }}>{w.undo}</button>
      <span className="grave-fuse" style={{ animationDuration: `${GRAVE_MS}ms` }} aria-hidden="true" />
    </li>
  );
}

export function Memory() {
  const w = useWords();
  const notes = useStore((s) => s.notes);
  const terms = useStore((s) => s.settings.terms);
  const [graves, setGraves] = useState<Grave[]>([]);
  const [text, setText] = useState("");
  const drop = (id: number) => setGraves((g) => g.filter((x) => x.id !== id));
  const add = () => {
    const v = text.trim();
    if (!v) return;
    send({ type: "note", old: "", new: v });
    setText("");
  };
  return (
    <section className="room memory" aria-labelledby="memory-title">
      <header className="room-head">
        <h1 id="memory-title">{w.memory.title}</h1>
        <p>{w.memory.lead}</p>
        <NotesLink />
      </header>
      <Graves graves={graves} drop={drop} />
      {notes.length === 0 ? (
        <p className="room-empty">{w.memory.empty}</p>
      ) : (
        <>
          <p className="count">{w.memory.count(notes.length)}</p>
          <ul className="notes">
            {notes.map((n) => <Note key={n} text={n} onForget={(t) => setGraves((g) => [...g.slice(-2), { id: ++graveId, text: t }])} />)}
          </ul>
        </>
      )}
      <form className="note-add" onSubmit={(e) => { e.preventDefault(); add(); }}>
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder={w.memory.add} aria-label={w.memory.addLabel} />
        <button type="submit" aria-label={w.memory.addLabel} disabled={!text.trim()}><Plus /></button>
      </form>
      <header className="room-head sub">
        <h2>{w.memory.termsTitle}</h2>
        <p>{w.memory.termsLead}</p>
      </header>
      <Words items={terms} onChange={(next) => setSetting("terms", next)} placeholder={w.memory.termAdd} removeLabel={w.memory.removeTerm} />
    </section>
  );
}
