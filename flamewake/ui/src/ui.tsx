// Small shared controls: a row with a sentence, a switch, a segmented choice, a slider, removable words.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Cross } from "./icons";

/** A settings row: the title, one sentence, the control; flashes warm when its value was just saved. */
export function Row({ title, lead, flash, note, children, wide }: { title: string; lead?: string; flash?: number; note?: string; children?: ReactNode; wide?: boolean }) {
  const [k, setK] = useState(0);
  useEffect(() => { if (flash) setK(flash); }, [flash]);
  return (
    <div className={"row" + (wide ? " wide" : "")}>
      {k > 0 && <span className="flash" key={k} aria-hidden="true" />}
      <div className="row-text">
        <div className="row-title">{title}</div>
        {lead && <div className="row-lead">{lead}</div>}
        {note && <div className="row-note" role="status">{note}</div>}
      </div>
      <div className="row-control">{children}</div>
    </div>
  );
}

export function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button type="button" role="switch" aria-checked={on} aria-label={label} className="switch" data-on={on} onClick={() => onChange(!on)}>
      <span className="switch-knob" />
    </button>
  );
}

export function Segmented<T extends string>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string }) {
  return (
    <div className="seg" role="radiogroup" aria-label={label}>
      {options.map(([v, text]) => (
        <button key={v} type="button" role="radio" aria-checked={v === value} data-on={v === value} onClick={() => onChange(v)}>{text}</button>
      ))}
    </div>
  );
}

/** Commits when the pointer is released or a key is pressed, so the core hears a value, not a drag. */
export function Slider({ value, min, max, step, onCommit, label, format }: { value: number; min: number; max: number; step: number; onCommit: (v: number) => void; label: string; format: (v: number) => string }) {
  const [v, setV] = useState(value);
  const drag = useRef(false);
  useEffect(() => { if (!drag.current) setV(value); }, [value]);
  const pct = ((v - min) / (max - min)) * 100;
  return (
    <div className="slider" style={{ ["--p" as string]: `${pct}%` }}>
      <input
        type="range" min={min} max={max} step={step} value={v} aria-label={label} aria-valuetext={format(v)}
        onChange={(e) => { setV(Number(e.target.value)); if (!drag.current) onCommit(Number(e.target.value)); }}
        onPointerDown={() => (drag.current = true)}
        onPointerUp={(e) => { drag.current = false; onCommit(Number((e.target as HTMLInputElement).value)); }}
      />
      <output>{format(v)}</output>
    </div>
  );
}

/** Small removable words with an input at the end. */
export function Words({ items, onChange, placeholder, removeLabel, mono }: { items: string[]; onChange: (next: string[]) => void; placeholder: string; removeLabel: (w: string) => string; mono?: boolean }) {
  const [text, setText] = useState("");
  const add = () => {
    const w = text.trim();
    setText("");
    if (w && !items.includes(w)) onChange([...items, w]);
  };
  const key = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") { e.preventDefault(); add(); }
    else if (e.key === "Backspace" && !text && items.length) onChange(items.slice(0, -1));
  };
  return (
    <ul className={"words" + (mono ? " mono" : "")}>
      {items.map((w) => (
        <li key={w}>
          <span>{w}</span>
          <button type="button" aria-label={removeLabel(w)} onClick={() => onChange(items.filter((x) => x !== w))}><Cross /></button>
        </li>
      ))}
      <li className="words-add">
        <input value={text} onChange={(e) => setText(e.target.value)} onKeyDown={key} onBlur={add} placeholder={placeholder} aria-label={placeholder} size={Math.max(8, placeholder.length)} />
      </li>
    </ul>
  );
}

/** Two small key caps, as in the fuse: "Esc Esc". */
export const Caps = ({ keys }: { keys: string[] }) => (
  <span className="caps" aria-hidden="true">{keys.map((k, i) => <kbd key={i}>{k}</kbd>)}</span>
);
