// What sits at the fire: the field, the round molten button, the drops that bud from it, and the chips above it.
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { Liquid } from "liquid-gooey";
import { MetalFx } from "metal-fx";
import { Down, Mic, Plus, Stop, Up } from "./icons";
import { Caps } from "./ui";
import { onLevel, patch, pressAt, SAY_LIMIT, say, send, setSetting, useStore } from "./core";
import { keyName, useWords } from "./words";
import { Fuse, Notices } from "./Chips";
import "./metal";

/** Holding the round button, or Space on it, talks. `hold` is shared with the first evening. */
export function RoundButton({ metal = true, size = 68 }: { metal?: boolean; size?: number }) {
  const w = useWords();
  const fire = useStore((s) => s.fire);
  const [held, setHeld] = useState(false);
  const heldRef = useRef(false);
  const eyes = useRef<SVGGElement | null>(null);
  const hold = (on: boolean) => {
    if (heldRef.current === on) return;
    heldRef.current = on;
    setHeld(on);
    send({ type: "talk", on });
  };
  useEffect(() => onLevel((v) => eyes.current?.style.setProperty("--level", String(v))), []);
  useEffect(() => {
    // the eyes follow the pointer by at most 2 px, and close when nobody has touched anything for a long time
    let raf = 0, sleep = 0;
    const wake = () => { eyes.current?.removeAttribute("data-sleep"); window.clearTimeout(sleep); sleep = window.setTimeout(() => eyes.current?.setAttribute("data-sleep", ""), 40_000); };
    const move = (e: PointerEvent) => {
      wake();
      if (raf) return;
      raf = requestAnimationFrame(() => {
        raf = 0;
        const g = eyes.current, r = g?.ownerSVGElement?.getBoundingClientRect();
        if (!g || !r) return;
        const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height / 2), d = Math.hypot(dx, dy) || 1, k = Math.min(1, d / 160);
        g.style.setProperty("--ex", String((dx / d) * k));
        g.style.setProperty("--ey", String((dy / d) * k * 0.7));
      });
    };
    wake();
    window.addEventListener("pointermove", move, { passive: true });
    window.addEventListener("keydown", wake);
    return () => { window.removeEventListener("pointermove", move); window.removeEventListener("keydown", wake); cancelAnimationFrame(raf); window.clearTimeout(sleep); };
  }, []);
  useEffect(() => () => { if (heldRef.current) send({ type: "talk", on: false }); }, []);
  const down = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = document.documentElement.clientWidth || 1;
    pressAt(e.clientX / r);
    hold(true);
  };
  const key = (e: KeyboardEvent<HTMLButtonElement>) => {
    if ((e.key === " " || e.key === "Enter") && !e.repeat) {
      e.preventDefault();
      pressAt(0.5);
      hold(e.type === "keydown");
    }
  };
  const btn = (
    <button
      type="button" className="hearth" data-held={held} data-fire={fire}
      style={{ width: size, height: size }}
      aria-label={w.holdLabel} aria-pressed={held}
      onPointerDown={down} onPointerUp={() => hold(false)} onPointerCancel={() => hold(false)} onLostPointerCapture={() => hold(false)}
      onKeyDown={key} onKeyUp={key} onBlur={() => hold(false)} onContextMenu={(e) => e.preventDefault()}
    >
      <svg viewBox="66 128 124 82" width={size * 0.66} height={(size * 0.66 * 82) / 124} aria-hidden="true" className="face" data-fire={fire} data-held={held}>
        <g ref={eyes} className="eyes">
          <path className="eye" d="M96 150C104 158 106 174 100 188C91 180 89 162 96 150Z" />
          <path className="eye" d="M162 150C169 162 167 180 158 188C152 174 154 158 162 150Z" />
        </g>
      </svg>
    </button>
  );
  return metal ? (
    <MetalFx variant="circle" preset="gold" theme="dark" borderRadius={size / 2} ringCssPx={6} disableGlow className="molten" style={{ borderRadius: "50%" }}>{btn}</MetalFx>
  ) : btn;
}

interface DropDef { id: string; label: string; icon: ReactNode; on: () => void; show: boolean }

export function Dock() {
  const w = useWords();
  const fire = useStore((s) => s.fire);
  const draft = useStore((s) => s.draft);
  const said = useStore((s) => s.said.length);
  const mics = useStore((s) => s.mics);
  const mic = useStore((s) => s.settings.mic);
  const talkKey = useStore((s) => s.settings.talk_key);
  const system = useStore((s) => s.system);
  const view = useStore((s) => s.view);
  const away = useStore((s) => s.awayFromBottom);
  const phone = useStore((s) => s.host.phone);
  const [micOpen, setMicOpen] = useState(false);
  const [near, setNear] = useState(false);
  const leave = useRef(0);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => { if (view === "talk") input.current?.focus({ preventScroll: true }); }, [view]);
  const busy = fire !== "off" && fire !== "waiting";
  const drops: DropDef[] = [
    { id: "stop", label: w.stop, icon: <Stop />, on: () => send({ type: "stop" }), show: fire !== "off" },
    { id: "mic", label: w.micPick, icon: <Mic />, on: () => setMicOpen((o) => !o), show: mics.length > 1 && !busy && (near || micOpen) },
    { id: "clear", label: w.clear, icon: <Plus />, on: () => { send({ type: "clear" }); patch({ said: [], acts: [], answers: [] }); }, show: said > 0 && !busy && (near || phone) },
    { id: "down", label: w.down, icon: <Down />, on: () => document.dispatchEvent(new Event("flamewake:down")), show: away && view === "talk" },
  ];
  const shown = drops.filter((d) => d.show);
  const slot = (i: number, n: number) => {
    const spread = n === 1 ? [0] : n === 2 ? [-1, 1] : n === 3 ? [-1.5, 0, 1.5] : [-2, -0.7, 0.7, 2];
    const a = (spread[i] ?? 0);
    return { x: Math.round(a * 56), y: -Math.round(64 - Math.abs(a) * 7) };
  };
  const length = draft.trim().length;
  const sendable = length > 0 && length <= SAY_LIMIT;
  const submit = (e: { preventDefault(): void }) => {
    e.preventDefault();
    say(draft);
  };
  const field = (
    <form className="field" onSubmit={submit} data-lit={draft.length > 0}>
      <input
        ref={input} type="text" value={draft} placeholder={w.field} aria-label={w.fieldLabel} autoComplete="off" spellCheck={false} enterKeyHint="send"
        onChange={(e) => patch({ draft: e.target.value })}
      />
      <button type="submit" className="send" aria-label={w.send} disabled={!sendable} tabIndex={sendable ? 0 : -1}><Up /></button>
    </form>
  );
  // A phone has no key and no microphone to press: the state, the drops that still make sense, and the field.
  if (phone) return (
    <div className="dock">
      <Notices />
      <Fuse />
      <div className="phone-bar">
        <div className="status" aria-live="polite"><span className="status-word" data-fire={fire}>{w.status[fire]}</span></div>
        <div className="phone-drops">
          {shown.map((d) => <button key={d.id} type="button" className="drop" aria-label={d.label} title={d.label} onClick={d.on} data-id={d.id}>{d.icon}</button>)}
        </div>
      </div>
      {field}
    </div>
  );
  return (
    <div className="dock">
      <Notices />
      <Fuse />
      {field}
      <div
        className="hearth-wrap" data-near={near}
        onPointerEnter={() => { window.clearTimeout(leave.current); setNear(true); }}
        onPointerLeave={() => { leave.current = window.setTimeout(() => setNear(false), 350); }}
        onFocus={() => { window.clearTimeout(leave.current); setNear(true); }}
        onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setNear(false); }}
      >
        {near && <span className="hearth-zone" aria-hidden="true" />}
        <Liquid blur={7} contrast={20} fill="#D9480F" className="drops" style={{ width: 68, height: 68 }} filterPadding={60}>
          {drops.map((d) => {
            const i = shown.indexOf(d);
            const p = i < 0 ? { x: 0, y: 0 } : slot(i, shown.length);
            return (
              <Liquid.Item key={d.id} x={p.x} y={p.y} transition="bouncy" delay={i < 0 ? 0 : i * 40} style={{ position: "absolute", left: 12, top: 12, width: 44, height: 44, borderRadius: 22, opacity: i < 0 ? 0 : 1, transition: "opacity .18s", pointerEvents: i < 0 ? "none" : "auto" }}>
                <button type="button" className="drop" aria-label={d.label} title={d.label} onClick={d.on} tabIndex={i < 0 ? -1 : 0} aria-hidden={i < 0} data-id={d.id}>{d.icon}</button>
              </Liquid.Item>
            );
          })}
          <Liquid.Item x={0} y={0} style={{ position: "absolute", left: 0, top: 0, width: 68, height: 68, borderRadius: 34 }}>
            <RoundButton />
          </Liquid.Item>
        </Liquid>
        {micOpen && <MicList onClose={() => setMicOpen(false)} mics={mics} mic={mic} />}
      </div>
      <div className="status" aria-live="polite">
        <span className="status-word" data-fire={fire}>{w.status[fire]}</span>
        <span className="status-hint"><Caps keys={[keyName(talkKey, w, system)]} /> <span>{fire === "listening" ? w.release : w.hold}</span></span>
      </div>
    </div>
  );
}

function MicList({ mics, mic, onClose }: { mics: string[]; mic: string | null; onClose: () => void }) {
  const w = useWords();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => { ref.current?.querySelector<HTMLButtonElement>("[aria-checked=true]")?.focus(); }, []);
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape") { e.stopPropagation(); onClose(); }
  };
  return (
    <div className="miclist" ref={ref} role="radiogroup" aria-label={w.micPick} onKeyDown={key}>
      {mics.map((m) => (
        <button key={m} type="button" role="radio" aria-checked={m === mic} onClick={() => { setSetting("mic", m); onClose(); }}>{m}</button>
      ))}
    </div>
  );
}
