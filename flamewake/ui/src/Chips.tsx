// Chips that bud from the hearth: what needs you, the fuse, and what is wrong. One at a time.
import { useEffect, useRef } from "react";
import { goto, SAY_LIMIT, send, useStore } from "./core";
import { Caps } from "./ui";
import { useWords } from "./words";

function Fuse() {
  const w = useWords();
  const fuse = useStore((s) => s.fuse);
  const svg = useRef<SVGSVGElement>(null);
  const box = useRef<SVGRectElement>(null);
  const dot = useRef<SVGCircleElement>(null);
  const coal = useRef<SVGRectElement>(null);
  const at = useRef(0);
  useEffect(() => { at.current = performance.now(); }, [fuse]);
  useEffect(() => {
    if (!fuse) return;
    let raf = 0;
    const tick = () => {
      const rect = box.current, d = dot.current, c = coal.current;
      const sv = svg.current;
      if (sv && rect && d && c) {
        const bw = sv.clientWidth - 1.5, bh = sv.clientHeight - 1.5;
        for (const r of [rect, c]) { r.setAttribute("width", String(bw)); r.setAttribute("height", String(bh)); r.setAttribute("rx", String(bh / 2)); }
        const total = rect.getTotalLength();
        const left = Math.max(0, fuse.left - (performance.now() - at.current) / 1000);
        const p = Math.min(1, left / fuse.total);
        // the lit line is what is left; the point runs along the edge and leaves a charred line behind
        rect.style.strokeDasharray = `${total * p} ${total}`;
        c.style.strokeDasharray = `${total * (1 - p)} ${total}`;
        c.style.strokeDashoffset = String(-(total * p));
        const pt = rect.getPointAtLength(total * p);
        d.setAttribute("cx", String(pt.x));
        d.setAttribute("cy", String(pt.y));
      }
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [fuse]);
  if (!fuse) return null;
  return (
    <div className="chip fuse" role="status" aria-label={w.fuseLabel}>
      <svg ref={svg} className="fuse-line" aria-hidden="true">
        <rect ref={coal} x="0.75" y="0.75" className="char" />
        <rect ref={box} x="0.75" y="0.75" className="lit" />
        <circle ref={dot} r="2.6" className="point" />
      </svg>
      <span className="chip-text">{fuse.text}</span>
      <button type="button" className="fuse-cancel" onClick={() => send({ type: "stop" })} aria-label={w.fuseCancelButton}>
        <Caps keys={["Esc", "Esc"]} /> <span>{w.fuseCancel}</span>
      </button>
    </div>
  );
}

function Notices() {
  const w = useWords();
  const fire = useStore((s) => s.fire);
  const needs = useStore((s) => s.needs);
  const fuse = useStore((s) => s.fuse);
  const key = useStore((s) => s.settings.key);
  const model = useStore((s) => s.settings.model);
  const mics = useStore((s) => s.mics.length);
  const view = useStore((s) => s.view);
  const checks = useStore((s) => s.checks);
  const phone = useStore((s) => s.host.phone);
  const long = useStore((s) => s.draft.trim().length > SAY_LIMIT);
  const behind = useStore((s) => s.behind);
  if (fuse || view.startsWith("e")) return null;
  // Said right at the field, which keeps the text to be shortened.
  if (long) return <Notice bad text={w.tooLong(SAY_LIMIT)} />;
  if (fire === "needs") return <div className="chip needs" role="alert"><span className="chip-text">{needs}</span></div>;
  if (behind) return <Notice bad text={w.behind} />;
  const head = checks.key;
  const ears = checks.ears;
  if (!key && !model) return <Notice text={w.noKeyNotice} action={w.toSettings} on={() => goto("settings")} />;
  if (head && !head.ok && head.progress >= 1) return <Notice bad text={head.text || w.headBad} action={model ? w.settings.recheck : w.checkKey} on={() => send({ type: "check", what: "key" })} />;
  if (ears && !ears.ok) {
    const loading = ears.progress < 1;
    return <Notice text={loading ? w.earsLoading(Math.round(ears.progress * 100)) : ears.text || w.earsMissing} progress={loading ? ears.progress : undefined} action={loading ? undefined : w.earsDownload} on={() => send({ type: "fix", what: "ears" })} />;
  }
  if (mics === 0 && !phone) return <Notice text={w.noMicNotice} action={w.toSettings} on={() => goto("settings")} />;
  return null;
}

function Notice({ text, action, on, bad, progress }: { text: string; action?: string; on?: () => void; bad?: boolean; progress?: number }) {
  return (
    <div className={"chip notice" + (bad ? " bad" : "")} role="status">
      <span className="chip-text">{text}</span>
      {action && <button type="button" className="chip-action" onClick={on}>{action}</button>}
      {progress !== undefined && <span className="chip-progress" style={{ ["--p" as string]: `${progress * 100}%` }} />}
    </div>
  );
}

export { Fuse, Notices };
