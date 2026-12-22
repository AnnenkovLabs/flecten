// The window: the fire at the bottom, the room above it, and the chrome that stays above the waves.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { DistortionWave, type DistortionWaveHandle } from "distortion-waves";
import { MetalText } from "metal-fx";
import { connect, enable, goto, passKey, send, state, useStore, views, type View } from "./core";
import { fireMayStart, openFireGate, startFire } from "./fire";
import { Evening, EveningBar, steps as eveningSteps, useSteps } from "./Evening";
import { Memory } from "./Memory";
import { Settings } from "./Settings";
import { Talk } from "./Talk";
import { useWords } from "./words";

// Our colours, not a preset: flame, gold, white-hot, ember. Ahead of the front it is white-gold, behind it ember.
const palette = {
  colors: [[255, 122, 47], [255, 192, 106], [255, 244, 220], [217, 72, 15], [255, 122, 47], [255, 192, 106], [122, 27, 12]] as [number, number, number][],
  ahead: [255, 226, 170] as [number, number, number],
  behind: [217, 72, 15] as [number, number, number],
};

function Room({ view }: { view: View | null }) {
  if (!view) return null;
  if (view.startsWith("e")) return <Evening view={view} />;
  return view === "memory" ? <Memory /> : view === "settings" ? <Settings /> : <Talk />;
}

function Nav() {
  const w = useWords();
  const view = useStore((s) => s.view);
  const steps = useSteps();
  const evening = view.startsWith("e");
  return (
    <header className="chrome">
      <div className="brand" data-hidden={view === "e1"}><MetalText font="300 17px/1.2 Geologica, sans-serif" color="#ffc06a" strength={0.7} metalOpacity={0.55} innerShadow={null}>Flamewake</MetalText></div>
      {evening ? (
        <ol className="steps" aria-label={w.evening.stepsLabel}>
          {steps.map((s, i) => {
            const at = steps.indexOf(view);
            return (
              <li key={s} data-state={i < at ? "past" : i === at ? "now" : "next"}>
                <button type="button" disabled={i >= at} onClick={(e) => goto(s, e.currentTarget)} aria-current={i === at ? "step" : undefined}>{w.evening.steps[eveningSteps.indexOf(s)]}</button>
              </li>
            );
          })}
        </ol>
      ) : (
        <nav className="rooms" aria-label={w.rooms}>
          {views.map((v) => (
            <button key={v} type="button" className="room-link" aria-current={v === view ? "page" : undefined} data-on={v === view} onClick={(e) => goto(v, e.currentTarget)}>{w.nav[v as "talk"]}</button>
          ))}
        </nav>
      )}
    </header>
  );
}

/** The engine did not start: its own sentence when it has one. */
function Offline() {
  const w = useWords();
  const error = useStore((s) => s.host.error);
  return (
    <main className="screen center">
      <div className="coal" aria-hidden="true" />
      <h1>{w.offlineTitle}</h1>
      <p className="lead">{error || w.offlineBody}</p>
      <button type="button" className="btn primary" onClick={() => enable(true)}>{w.retry}</button>
    </main>
  );
}

/** The next room waits in the slot that is not showing; the wave carries the window over to it. */
function Rooms({ still }: { still: boolean }) {
  const view = useStore((s) => s.view);
  const wave = useStore((s) => s.wave);
  const evening = view.startsWith("e");
  const [slots, setSlots] = useState<[View | null, View | null]>([view, null]);
  const [revealed, setRevealed] = useState(false);
  const shown = useRef<View>(view);
  const handle = useRef<DistortionWaveHandle>(null);
  // The first picture for the lens is taken before the fire draws again (see holdFire).
  useLayoutEffect(() => {
    void Promise.race([handle.current?.prepare() ?? Promise.resolve(), new Promise((r) => window.setTimeout(r, 3500))]).then(() => window.setTimeout(openFireGate, 150));
  }, []);
  useEffect(() => {
    if (view === shown.current) return;
    shown.current = view;
    const target = revealed ? 0 : 1;
    setSlots((s) => (target === 0 ? [view, s[1]] : [s[0], view]));
    setRevealed(!revealed);
    // When the wave is over the old room goes, or it would keep working unseen.
    const t = window.setTimeout(() => setSlots(target === 0 ? [view, null] : [null, view]), 4000);
    return () => window.clearTimeout(t);
  }, [view]);
  return (
    <DistortionWave
      ref={handle} prewarm={false} className="waves" revealed={revealed} revealedContent={<div className="view"><Room view={slots[1]} /></div>}
      palette={palette} type="vertical" source={wave ?? undefined} reducedMotion={still ? "always" : "never"}
      waveStyle={{ amplitude: 26, aberration: 0.5, particleCount: 40, rimStrength: 0.5 }}
      overlay={<div className="overlay">{evening && <EveningBar />}<Nav /></div>}
    >
      <div className="view"><Room view={slots[0]} /></div>
    </DistortionWave>
  );
}

export function App() {
  const ready = useStore((s) => s.ready);
  const status = useStore((s) => s.host.status);
  const phone = useStore((s) => s.host.phone);
  const locale = useStore((s) => s.host.locale);
  const lit = useStore((s) => s.lit);
  const view = useStore((s) => s.view);
  const calm = useStore((s) => s.settings.calm);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [reduced, setReduced] = useState(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
  const w = useWords();
  // Dark and pressed show the room with the spark; an engine that is not there yet shows the coal, unless it is being lit from the spark (then the spark stays until the wave); a failed one shows why.
  const screen = status === "failed" ? "offline" : ready || status === "off" || (lit && view === "e1") ? "rooms" : "loading";

  useEffect(() => { connect(); }, []);
  useEffect(() => { document.documentElement.lang = locale; document.title = "Flamewake"; }, [locale]);
  document.documentElement.dataset.phone = phone ? "1" : "0";
  useEffect(() => {
    const m = matchMedia("(prefers-reduced-motion: reduce)");
    const on = () => setReduced(m.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  const still = calm || reduced;
  const stillRef = useRef(still);
  stillRef.current = still;
  document.documentElement.dataset.calm = still ? "1" : "0";

  useEffect(() => {
    if (!canvas.current || screen === "loading") return;
    let stop = () => {};
    let gone = false;
    void (screen === "rooms" ? fireMayStart() : Promise.resolve()).then(() => {
      if (!gone && canvas.current) stop = startFire(canvas.current, () => (state.view === "e1" && !state.lit) || !state.ready, () => stillRef.current);
    });
    return () => { gone = true; stop(); };
  }, [ready, screen]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // Typing anywhere in the conversation goes into the field.
      if (state.view === "talk" && e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && !(e.target as Element).closest?.(e.key === " " ? "input, textarea, button" : "input, textarea")) document.querySelector<HTMLInputElement>(".field input")?.focus();
      // Escape stops what runs; when nothing runs (a calm fire, or only waiting for the user with no fuse open) it closes the screen.
      if (e.key === "Escape" && !e.defaultPrevented) send(state.fire !== "off" && !(state.fire === "needs" && !state.fuse) ? { type: "stop" } : { type: "leave" });
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") passKey(e);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  const style = { ["--room" as string]: view } as CSSProperties;
  const evening = view.startsWith("e");
  return (
    <div id="stage" className="stage" style={style} data-view={view} data-ready={ready} data-evening={evening}>
      <canvas className="fire" ref={canvas} aria-hidden="true" />
      {screen === "loading" ? (
        <main className="screen center"><div className="coal breathing" aria-hidden="true" /><p className="lead" role="status">{w.loading}</p></main>
      ) : screen === "offline" ? <Offline /> : (
        <>
          <Rooms still={still} />
        </>
      )}
    </div>
  );
}
