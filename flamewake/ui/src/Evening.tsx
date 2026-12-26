// The first evening: four steps, no tour. Dark, Head, Ears, Hands.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Blade } from "./icons";
import { Creature } from "./Creature";
import { Study } from "./Study";
import { enable, goto, patch, send, setSetting, startStudy, useStore, type Lang, type View } from "./core";
import { RoundButton } from "./Dock";
import { Perms, usePerms } from "./Perms";
import { ModelChooser } from "./Models";
import { EarsRow, KeyField, KeyLink, langNames, MicRow, TalkKeyRow } from "./Settings";
import { Caps, Segmented } from "./ui";
import { keyName, useWords } from "./words";

export const steps: View[] = ["e1", "e2", "e3", "e4", "e5"];

/** The steps of this evening: the ears are the computer's business, so a phone skips them. */
export function useSteps() {
  const phone = useStore((s) => s.host.phone);
  return phone ? steps.filter((s) => s !== "e4") : steps;
}

/** The only spark in the black window: its tip is the pointer. Still, it follows and nothing else. */
function Spark({ still }: { still: boolean }) {
  const el = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const at = { x: window.innerWidth * 0.5, y: window.innerHeight * 0.62, vx: 0, vy: 0 };
    let raf = 0, last = { x: at.x, y: at.y }, t0 = performance.now();
    const move = (e: PointerEvent) => { at.x = e.clientX; at.y = e.clientY; };
    const tick = (now: number) => {
      const vx = at.x - last.x, vy = at.y - last.y;
      last = { x: at.x, y: at.y };
      at.vx += (vx - at.vx) * 0.25;
      at.vy += (vy - at.vy) * 0.25;
      const sp = still ? 0 : Math.min(1, Math.hypot(at.vx, at.vy) / 40);
      const ang = Math.atan2(at.vy, at.vx) * (sp > 0.05 ? 1 : 0);
      const breathe = still ? 1 : 1 + Math.sin((now - t0) / 650) * 0.025;
      if (el.current) el.current.style.transform = `translate(${at.x - 1}px, ${at.y - 1}px) scale(${breathe}) rotate(${ang * 0.12}rad) scaleY(${1 + sp * 0.9})`;
      raf = requestAnimationFrame(tick);
    };
    window.addEventListener("pointermove", move, { passive: true });
    raf = requestAnimationFrame(tick);
    return () => { window.removeEventListener("pointermove", move); cancelAnimationFrame(raf); };
  }, [still]);
  return <div className="spark" ref={el} aria-hidden="true"><Blade /></div>;
}

const Page = ({ n, children, wide }: { n: number; children: ReactNode; wide?: boolean }) => <section className={"room evening e" + n + (wide ? " wide" : "")}>{children}</section>;

export function finish(hide: boolean) {
  setSetting("met", true);
  patch({ view: "talk", wave: null });
  if (hide) window.setTimeout(() => send({ type: "leave" }), 900);
}

/** The action row of every step stays above the fire; only the room above it scrolls. */
export function EveningBar() {
  const w = useWords();
  const list = useSteps();
  const view = useStore((s) => s.view);
  const has = useStore((s) => s.settings.key || s.settings.model !== null);
  const ever = useStore((s) => s.everHeard);
  const phase = useStore((s) => s.study.phase);
  const i = list.indexOf(view);
  if (i < 1) return null;
  const back = list[i - 1]!;
  const forward = (disabled = false) => <button type="button" className="btn primary" disabled={disabled} onClick={(e) => goto(list[i + 1]!, e.currentTarget)}>{w.evening.next}</button>;
  const skip = <button type="button" className="btn ghost" onClick={(e) => goto(list[i + 1]!, e.currentTarget)}>{w.evening.study.skip}</button>;
  let right;
  // Without a model the evening cannot go on, so it can be put off: the engine goes out and Flecten comes back.
  const putOff = () => { enable(false); send({ type: "leave" }); };
  if (view === "e2") right = <>{!has && <button type="button" className="btn ghost" onClick={putOff}>{w.evening.later}</button>}{forward(!has)}</>;
  else if (view === "e3") {
    right = phase === "done" ? forward() : (
      <>
        {skip}
        {phase !== "working" && <button type="button" className="btn primary" onClick={startStudy}>{phase === "failed" ? w.evening.study.again : w.evening.study.go}</button>}
      </>
    );
  } else if (view === "e4") right = ever ? forward() : skip;
  else right = <button type="button" className="btn" onClick={() => finish(false)}>{w.evening.later}</button>;
  return (
    <div className="evening-bar" data-wide={i > 1} role="group" aria-label={w.evening.stepsLabel}>
      <button type="button" className="btn ghost" onClick={(e) => goto(back, e.currentTarget)}>{w.evening.back}</button>
      <div className="bar-right">{right}</div>
    </div>
  );
}

function One() {
  const w = useWords();
  const lang = useStore((s) => s.settings.lang);
  const lit = useStore((s) => s.lit);
  const ready = useStore((s) => s.ready);
  const met = useStore((s) => s.settings.met);
  const status = useStore((s) => s.host.status);
  const calm = useStore((s) => s.settings.calm);
  const still = calm || matchMedia("(prefers-reduced-motion: reduce)").matches;
  const body = useRef<HTMLDivElement>(null);
  const [flared, setFlared] = useState(false);
  // Before the engine runs there is nobody to tell: the choice waits for its first hello.
  const [chosen, choose] = useState<Lang | null>(null);
  const locale = useStore((s) => s.host.locale);
  const cold = useRef(!ready);
  const guess: Lang = locale === "ru" || locale === "uk" ? locale : "en";
  // "Разжечь": the engine starts, the coal flares and opens its eyes, and when the engine has answered the wave starts from it
  const light = () => {
    patch({ lit: true });
    if (status !== "on") enable(true);
    window.setTimeout(() => setFlared(true), calm ? 300 : 1100);
  };
  useEffect(() => {
    if (!ready) return;
    const wanted = chosen ?? (cold.current && !met ? guess : lang);
    if (wanted !== lang) setSetting("lang", wanted);
    if (lit && flared) goto(met ? "talk" : "e2", body.current);
  }, [lit, flared, ready]);
  return (
    <Page n={1}>
      <Spark still={still} />
      <Creature ref={body} lit={lit} still={still} />
      <h1 className="big">{w.evening.one.title}</h1>
      <p className="lead">{w.evening.one.lead}</p>
      <div className="e1-lang"><Segmented value={chosen ?? (ready ? lang : guess)} options={langNames} label={w.evening.one.langLabel} onChange={(v) => { choose(v); if (ready) setSetting("lang", v); }} /></div>
      <button type="button" className="btn primary go" onClick={light} disabled={lit} autoFocus>{w.evening.one.go}</button>
    </Page>
  );
}

function Two() {
  const w = useWords();
  const t = w.evening.two;
  const model = useStore((s) => s.settings.model);
  const check = useStore((s) => s.checks.key);
  return (
    <Page n={2}>
      <h1>{t.title}</h1>
      <p className="lead">{t.lead}</p>
      <ModelChooser />
      {model ? check && !check.ok && check.progress >= 1 && <p className="row-note" role="status">{check.text}</p> : <><KeyField /><KeyLink /></>}
      <p className="fine">{t.privacy}</p>
    </Page>
  );
}

function Three() {
  const w = useWords();
  const t = w.evening.three;
  const heard = useStore((s) => s.heard);
  const said = useStore((s) => s.said);
  const ever = useStore((s) => s.everHeard);
  const talkKey = useStore((s) => s.settings.talk_key);
  const system = useStore((s) => s.system);
  const ears = useStore((s) => s.checks.ears);
  const lastWords = useRef("");
  const words = (heard.firm + (heard.loose ? " " + heard.loose : "")).trim();
  if (words) lastWords.current = words;
  const spoken = words || (ever ? lastWords.current || said[said.length - 1]?.text || "" : "");
  const k = keyName(talkKey, w, system);
  useEffect(() => { send({ type: "check", what: "ears" }); }, []);
  return (
    <Page n={4} wide>
      <div className="ev-left">
      <h1>{t.title}</h1>
      <p className="lead">{t.lead}</p>
      <div className="e4-rows"><MicRow /><TalkKeyRow /><EarsRow /></div>
      </div>
      <div className="e4-stage">
        <RoundButton size={84} />
        <p className="fine hold">{t.hold(k)} {t.holdAlt}</p>
        <p className={"spoken" + (spoken ? " on" : "")} aria-live="polite">{spoken || t.words}</p>
        {ever && <p className="good" role="status">{t.good}</p>}
        {ears && !ears.ok && <p className="fine">{t.ears}</p>}
      </div>
    </Page>
  );
}

function Four() {
  const w = useWords();
  const t = w.evening.four;
  const talkKey = useStore((s) => s.settings.talk_key);
  const system = useStore((s) => s.system);
  const said = useStore((s) => s.said.length);
  const first = useRef(said);
  const view = useStore((s) => s.view);
  const phone = useStore((s) => s.host.phone);
  const { all } = usePerms();
  const k = keyName(talkKey, w, system);
  // This page stays for the time of the wave when the next room is already there, and must not act from behind it.
  useEffect(() => { if (said > first.current && view === steps[4]) finish(true); }, [said]);
  return (
    <Page n={5} wide>
      <div className="ev-left">
      <h1>{t.title}</h1>
      <p className="lead">{t.lead}</p>
      <Perms />
      <p className={"fine" + (all ? " ok" : "")}>{all ? t.allOk : t.waiting}</p>
      </div>
      {!phone && (
        <div className="deed">
          <h2>{t.deedTitle}</h2>
          <p>{t.deed(k)}</p>
          <div className="deed-hold"><RoundButton size={84} /><Caps keys={[k]} /></div>
        </div>
      )}
    </Page>
  );
}

export function Evening({ view }: { view: View }) {
  return view === "e1" ? <One /> : view === "e2" ? <Two /> : view === "e3" ? <Study /> : view === "e4" ? <Three /> : <Four />;
}
