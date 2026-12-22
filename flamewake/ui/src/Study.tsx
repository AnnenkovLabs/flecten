// The third evening step: the agent looks around with read-only commands and writes notes while it works.
// The page only watches: what it is doing now cools into ash above, and every new note buds out of the fire.
import { useEffect, useRef, useState } from "react";
import { Creature } from "./Creature";
import { useStore } from "./core";
import { Note } from "./Memory";
import { useWords } from "./words";

const SHOWN = 4;

export function Study() {
  const w = useWords();
  const t = w.evening.study;
  const study = useStore((s) => s.study);
  const notes = useStore((s) => s.notes);
  const calm = useStore((s) => s.settings.calm);
  const failed = useStore((s) => s.checks.study);
  const mine = study.phase === "idle" ? [] : notes.slice(study.before);
  const seen = useRef(mine.length);
  const [budding, setBudding] = useState(false);
  useEffect(() => {
    if (mine.length <= seen.current) return;
    setBudding(true);
    const id = window.setTimeout(() => setBudding(false), 1000);
    return () => window.clearTimeout(id);
  }, [mine.length]);
  const working = study.phase === "working";
  const lit = study.phase !== "idle";
  const recent = study.lines.slice(-SHOWN);
  return (
    <section className="room evening e3">
      <svg className="defs" width="0" height="0" aria-hidden="true">
        <filter id="goo"><feGaussianBlur in="SourceGraphic" stdDeviation="5" result="b" /><feColorMatrix in="b" values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 20 -9" result="goo" /><feComposite in="SourceGraphic" in2="goo" operator="over" /></filter>
      </svg>
      <h1>{t.title}</h1>
      <p className="lead">{t.lead}</p>
      <div className="study-stage">
        <Creature lit={lit} look={working} still={calm || matchMedia("(prefers-reduced-motion: reduce)").matches} />
        <div className="study-side">
          {study.phase === "idle" && <p className="fine">{t.fine}</p>}
          {working && (
            <ol className="study-lines" aria-label={t.lines} aria-live="polite">
              {recent.length === 0 && <li className="study-line" data-age="0">{t.starting}</li>}
              {recent.map((line, i) => {
                const age = recent.length - 1 - i;
                return <li key={study.lines.length - recent.length + i} className={"study-line" + (age >= SHOWN - 1 ? " gone" : "")} data-age={age}>{line}</li>;
              })}
            </ol>
          )}
          {study.phase === "done" && <p className="study-done" role="status">{t.done}</p>}
          {study.phase === "failed" && <p className="study-done" role="alert">{failed?.text || t.failed}</p>}
        </div>
      </div>
      {mine.length > 0 && (
        <ul className="notes study-notes" data-budding={budding} aria-label={t.notes}>
          {mine.map((n, i) => <Note key={n} text={n} bud={i >= seen.current} onForget={() => {}} />)}
        </ul>
      )}
    </section>
  );
}
