// The talk: it rises from the fire. The newest thing is nearest to the fire and hot; older things rise and cool to ash.
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { patch, useStore, type Act, type Answer, type Said } from "./core";
import { Chevron } from "./icons";
import { Caps } from "./ui";
import { Dock } from "./Dock";
import { keyName, useWords, type Words } from "./words";

const LIMIT = 40;

interface TurnData { said: Said; acts: Act[]; answers: Answer[] }

/** A step that goes on in another call has the same words: it stays one line, in its latest state. */
function steps(acts: Act[]) {
  const lines = new Map<string, Act>();
  for (const a of acts) {
    const old = lines.get(a.text);
    if (a.text) lines.set(a.text, old ? { ...a, key: old.key, t0: old.t0 } : a);
  }
  return [...lines.values()];
}

const Turn = memo(function Turn({ turn, age, w }: { turn: TurnData; age: number; w: Words }) {
  const [open, setOpen] = useState(false);
  const shown = steps(turn.acts);
  const done = shown.filter((a) => a.state === "done");
  const rest = shown.filter((a) => a.state !== "done");
  const ms = done.length ? Math.max(...done.map((a) => a.t1)) - Math.min(...done.map((a) => a.t0)) : 0;
  const span = ms > 60 ? Math.max(1, Math.round(ms / 1000)) : 0;
  const dictated = turn.said.kind === "dictation";
  const line = turn.said.kind === "line";
  return (
    <article className="turn" data-age={Math.min(age, 5)}>
      {dictated ? (
        <p className={"dictated" + (turn.said.fresh ? " arrive" : "")}><b>{w.wrote}</b>{turn.said.text}</p>
      ) : line ? (
        <>
          {turn.said.from && <p className="asked">{w.lineAsks(turn.said.from)}</p>}
          <p className={"said line" + (turn.said.fresh ? " arrive" : "")}>{turn.said.text}</p>
        </>
      ) : (
        <p className={"said" + (turn.said.fresh ? " arrive" : "")}>{turn.said.text}</p>
      )}
      {(done.length > 0 || rest.length > 0) && (
        <ul className="acts" aria-label={w.stepsLabel}>
          {done.length > 0 && (
            <li className="fold" data-open={open}>
              <button type="button" aria-expanded={open} aria-label={open ? w.hideSteps : w.showSteps} onClick={() => setOpen(!open)}>
                <Chevron />
                <span>{w.doneSteps(done.length, span)}</span>
              </button>
              {open && (
                <ul className="done">
                  {done.map((a) => <li key={a.key}>{a.text}</li>)}
                </ul>
              )}
            </li>
          )}
          {rest.map((a) => (
            <li key={a.key} className={"act " + a.state}>
              <span className="act-dot" aria-hidden="true" />
              <span className="act-text">{a.text}</span>
              {a.state === "failed" && <span className="act-why">{w.failedStep}</span>}
              {a.state === "cancelled" && <span className="act-why">{w.cancelledStep}</span>}
            </li>
          ))}
        </ul>
      )}
      {turn.answers.map((a) => (
        <p key={a.key} className={"answer" + (a.fresh ? " arrive" : "")} aria-label={w.answerLabel}>{a.text}</p>
      ))}
    </article>
  );
});

export function Talk() {
  const w = useWords();
  const said = useStore((s) => s.said);
  const acts = useStore((s) => s.acts);
  const answers = useStore((s) => s.answers);
  const heard = useStore((s) => s.heard);
  const fire = useStore((s) => s.fire);
  const talkKey = useStore((s) => s.settings.talk_key);
  const system = useStore((s) => s.system);
  const phone = useStore((s) => s.host.phone);
  const [all, setAll] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const follow = useRef(true);

  const turns = useMemo<TurnData[]>(() => said.map((s) => ({ said: s, acts: acts.filter((a) => a.said === s.id), answers: answers.filter((a) => a.said === s.id) })), [said, acts, answers]);
  const shown = all ? turns : turns.slice(-LIMIT);
  const hidden = turns.length - shown.length;

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  });
  useEffect(() => {
    const down = () => {
      follow.current = true;
      scroller.current?.scrollTo({ top: scroller.current.scrollHeight, behavior: "smooth" });
    };
    document.addEventListener("flamewake:down", down);
    return () => document.removeEventListener("flamewake:down", down);
  }, []);
  const onScroll = () => {
    const el = scroller.current;
    if (!el) return;
    const away = el.scrollHeight - el.scrollTop - el.clientHeight > 48;
    follow.current = !away;
    if (away !== (document.documentElement.dataset.away === "1")) {
      document.documentElement.dataset.away = away ? "1" : "0";
      patch({ awayFromBottom: away });
    }
  };
  useEffect(() => () => { document.documentElement.dataset.away = "0"; patch({ awayFromBottom: false }); }, []);

  const listening = fire === "listening";
  const talking = heard.firm || heard.loose;
  const empty = turns.length === 0 && !talking && !listening;
  const key = keyName(talkKey, w, system);

  return (
    <section className="talk" aria-label={w.scrollLabel}>
      <div className="talk-scroll" ref={scroller} onScroll={onScroll} tabIndex={-1}>
        <div className="talk-in" role="log" aria-live="polite">
          {empty && (
            <div className="empty">
              <h2 className="empty-title">{w.emptyTitle}</h2>
              <p className="empty-body">{phone ? w.emptyPhone : w.emptyBody(key)}</p>
              <p className="empty-try">{w.emptyTry}</p>
              <ul className="examples">
                {w.examples.map((x) => (
                  <li key={x}><button type="button" onClick={() => { patch({ draft: x }); document.querySelector<HTMLInputElement>(".field input")?.focus(); }}>{x}</button></li>
                ))}
              </ul>
              <p className="empty-keys"><Caps keys={[key]} /></p>
            </div>
          )}
          {hidden > 0 && <button type="button" className="earlier" onClick={() => setAll(true)}>{w.earlier(hidden)}</button>}
          {shown.map((t, i) => <Turn key={t.said.id} turn={t} age={shown.length - 1 - i} w={w} />)}
          {(talking || listening) && (
            <p className="heard" aria-label={w.heardLabel}>
              {talking ? (<><span className="firm">{heard.firm}</span>{heard.firm && heard.loose ? " " : ""}<span className="loose">{heard.loose}</span></>) : <span className="loose breathing">{w.listeningNow}</span>}
            </p>
          )}
        </div>
      </div>
      <Dock />
    </section>
  );
}
