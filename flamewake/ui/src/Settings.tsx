// Settings: rows with a sentence each, in six groups. Every change works at once; there is no save button.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { enable, onLevel, send, setSetting, useStore, type Lang } from "./core";
import { Eye, EyeOff, Link } from "./icons";
import { ModelRow, useChosen } from "./Models";
import { Perms } from "./Perms";
import { Caps, Row, Segmented, Slider, Switch, Words } from "./ui";
import { keyName, money, useWords } from "./words";

export const langNames: [Lang, string][] = [["ru", "Русский"], ["uk", "Українська"], ["en", "English"]];

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="group">
      <h2>{title}</h2>
      <div className="group-rows">{children}</div>
    </section>
  );
}

export function TalkKeyRow() {
  const w = useWords();
  const code = useStore((s) => s.settings.talk_key);
  const system = useStore((s) => s.system);
  const flash = useStore((s) => s.flash.talk_key);
  const [asking, setAsking] = useState(false);
  useEffect(() => {
    if (!asking) return;
    const on = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      if (e.code === "Escape") return setAsking(false);
      // The engine cannot hold a key that writes a character.
      if (e.key.length === 1) return;
      setSetting("talk_key", e.code);
      setAsking(false);
    };
    window.addEventListener("keydown", on, true);
    return () => window.removeEventListener("keydown", on, true);
  }, [asking]);
  return (
    <Row title={w.settings.talkKey} lead={w.settings.talkKeyLead} flash={flash}>
      <button type="button" className={"keycap" + (asking ? " asking" : "")} onClick={() => setAsking(!asking)} onBlur={() => setAsking(false)} aria-live="polite">
        {asking ? <><span>{w.settings.talkKeyAsk}</span><small>{w.settings.talkKeyCancel}</small></> : <Caps keys={[keyName(code, w, system)]} />}
      </button>
    </Row>
  );
}

/** A small flame that follows the voice: the microphone is heard. */
function Hear() {
  const w = useWords();
  const el = useRef<HTMLSpanElement>(null);
  useEffect(() => onLevel((v) => el.current?.style.setProperty("--level", String(v))), []);
  return <span className="hear" ref={el} role="img" aria-label={w.micHeard}><i /><i /><i /><i /><i /></span>;
}

export function MicRow() {
  const w = useWords();
  const mics = useStore((s) => s.mics);
  const mic = useStore((s) => s.settings.mic);
  const flash = useStore((s) => s.flash.mic);
  const check = useStore((s) => s.checks.microphone);
  return (
    <Row title={w.settings.mic} lead={mics.length ? w.settings.micLead : w.settings.micNone} flash={flash} note={check && !check.ok ? check.text : undefined} wide>
      <div className="mics" role="radiogroup" aria-label={w.settings.mic}>
        {mics.length > 0 && (
          <button type="button" role="radio" aria-checked={mic === null} onClick={() => setSetting("mic", null)}>{w.settings.micDefault}</button>
        )}
        {mics.map((m) => <button key={m} type="button" role="radio" aria-checked={mic === m} onClick={() => setSetting("mic", m)}>{m}</button>)}
        <Hear />
      </div>
    </Row>
  );
}

export function EarsRow() {
  const w = useWords();
  const c = useStore((s) => s.checks.ears);
  useEffect(() => { send({ type: "check", what: "ears" }); }, []);
  // Only a running download reports less than the whole.
  const loading = c && !c.ok && c.progress < 1;
  return (
    <Row title={w.settings.ears} lead={w.settings.earsLead} note={c && !c.ok && !loading && c.text ? c.text : undefined}>
      {!c ? <span className="state wait">{w.settings.allowing}</span> : c.ok ? <span className="state ok">{w.settings.earsOk}</span> : loading ? (
        <>
          <span className="meter" style={{ ["--p" as string]: `${c.progress * 100}%` }} role="progressbar" aria-valuenow={Math.round(c.progress * 100)} aria-valuemin={0} aria-valuemax={100}><b>{Math.round(c.progress * 100)} %</b></span>
          <button type="button" className="textlink" onClick={() => send({ type: "cancel_download" })}>{w.earsCancel}</button>
        </>
      ) : (
        <button type="button" className="btn" onClick={() => send({ type: "fix", what: "ears" })}>{w.earsDownload}</button>
      )}
    </Row>
  );
}

/** The key field: paste, it is checked at once with a real request. Shared with the first evening. */
export function KeyField({ onOk }: { onOk?: () => void }) {
  const w = useWords();
  const c = useStore((s) => s.checks.key);
  const have = useStore((s) => s.settings.key);
  const [text, setText] = useState("");
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const sent = useRef("");
  const submit = (v: string) => {
    if (!v.trim() || sent.current === v) return;
    sent.current = v;
    setBusy(true);
    send({ type: "set", name: "key", value: v.trim() });
  };
  useEffect(() => { if (c && (c.progress >= 1 || c.ok)) { setBusy(false); if (c.ok && sent.current) onOk?.(); } }, [c, onOk]);
  useEffect(() => {
    if (text.trim().length < 12) return;
    const t = window.setTimeout(() => submit(text), 600);
    return () => window.clearTimeout(t);
  }, [text]);
  const state = busy ? "busy" : c?.ok && sent.current ? "ok" : c && !c.ok && sent.current ? "bad" : "idle";
  return (
    <div className="keyfield" data-state={state}>
      <div className="keyfield-input">
        <input
          type={show ? "text" : "password"} value={text} onChange={(e) => { sent.current = ""; setText(e.target.value); }}
          onKeyDown={(e) => { if (e.key === "Enter") submit(text); }}
          placeholder={have ? w.settings.keyHave : w.settings.keyPlaceholder} aria-label={w.settings.keyField} autoComplete="off" spellCheck={false}
        />
        <button type="button" className="iconbtn" aria-label={show ? w.evening.two.hide : w.evening.two.show} onClick={() => setShow(!show)}>{show ? <EyeOff /> : <Eye />}</button>
      </div>
      <button type="button" className="btn" disabled={!text.trim() || busy} onClick={() => submit(text)}>{w.checkKey}</button>
      <p className="keyfield-state" role="status">
        {busy ? <><span className="spin" aria-hidden="true" />{w.evening.two.checking}</> : state === "ok" ? w.evening.two.ok : state === "bad" ? c?.text : ""}
      </p>
    </div>
  );
}

export const KeyLink = () => {
  const w = useWords();
  return <button type="button" className="textlink" onClick={() => send({ type: "open", what: "key_page" })}><Link />{w.settings.keyWhere}</button>;
};

export const NotesLink = () => {
  const w = useWords();
  return <button type="button" className="textlink" onClick={() => send({ type: "open", what: "notes" })}><Link />{w.settings.openAtlas}</button>;
};

export function Settings() {
  const w = useWords();
  const s = useStore((x) => x.settings);
  const flash = useStore((x) => x.flash);
  const spent = useStore((x) => x.spent);
  const keyCheck = useStore((x) => x.checks.key);
  const background = useStore((x) => x.host.background);
  const locale = useStore((x) => x.host.locale);
  const phone = useStore((x) => x.host.phone);
  const [changing, setChanging] = useState(false);
  const chosen = useChosen();
  const g = w.settings.groups;
  const pct = Math.min(1, spent.hour / Math.max(0.01, s.usd_per_hour));
  return (
    <section className="room settings" aria-labelledby="settings-title">
      <header className="room-head"><h1 id="settings-title">{w.settings.title}</h1></header>

      <Group title={g.voice}>
        {!phone && <TalkKeyRow />}
        {!phone && <MicRow />}
        <EarsRow />
      </Group>

      <Group title={g.spend}>
        <Row title={w.settings.limit} lead={w.settings.limitLead} flash={flash.usd_per_hour} note={chosen && !chosen.priced ? w.settings.modelUnpriced : undefined} wide>
          <Slider value={s.usd_per_hour} min={0.5} max={20} step={0.5} label={w.settings.slider} format={(v) => w.settings.perHour(money(locale, v))} onCommit={(v) => setSetting("usd_per_hour", v)} />
          <div className="spent" style={{ ["--p" as string]: `${pct * 100}%` }} data-high={pct > 0.8}>
            <span className="spent-bar" aria-hidden="true" />
            <span className="spent-text">{w.settings.spentHour(money(locale, spent.hour), money(locale, s.usd_per_hour))}</span>
          </div>
        </Row>
      </Group>

      <Group title={g.privacy}>
        <Row title={w.settings.private} lead={w.settings.privateLead} flash={flash.private} wide>
          <Words items={s.private} onChange={(next) => setSetting("private", next)} placeholder={w.settings.privateAdd} removeLabel={w.settings.removePrivate} />
        </Row>
      </Group>

      <Group title={g.look}>
        <Row title={w.settings.lang} lead={w.settings.langLead} flash={flash.lang}>
          <Segmented value={s.lang} options={langNames} label={w.settings.lang} onChange={(v) => setSetting("lang", v)} />
        </Row>
        <Row title={w.settings.calm} lead={w.settings.calmLead} flash={flash.calm}>
          <Switch on={s.calm} label={w.settings.calm} onChange={(v) => setSetting("calm", v)} />
        </Row>
      </Group>

      <Group title={g.head}>
        <ModelRow />
        {s.model === null && (
          <>
            <Row title={w.settings.key} lead={w.settings.keyLead} flash={flash.key} note={keyCheck && !keyCheck.ok && keyCheck.progress >= 1 && !changing ? keyCheck.text : undefined} wide={changing}>
              {changing ? (
                <div className="key-change">
                  <KeyField onOk={() => setChanging(false)} />
                  <button type="button" className="textlink" onClick={() => setChanging(false)}>{w.close}</button>
                </div>
              ) : (
                <>
                  <span className={"state " + (s.key ? "ok" : "no")}>{s.key ? w.settings.keyYes : w.settings.keyNo}</span>
                  <button type="button" className="btn" onClick={() => setChanging(true)}>{s.key ? w.settings.keyChange : w.settings.keyAdd}</button>
                </>
              )}
            </Row>
            <div className="row-extra"><KeyLink /></div>
          </>
        )}
      </Group>

      <Group title={g.start}>
        <Row title={w.settings.together} lead={background ? w.settings.togetherBackground : w.settings.togetherLead} />
        <Row title={w.settings.data} lead={w.settings.dataLead}>
          <button type="button" className="btn" onClick={() => send({ type: "open", what: "notes" })}>{w.settings.openAtlas}</button>
        </Row>
        <div className="subhead">{w.settings.allow}</div>
        <Perms />
        <Row title={w.settings.quit} lead={w.settings.quitLead}>
          <button type="button" className="btn danger" onClick={() => enable(false)}>{w.settings.quitButton}</button>
        </Row>
      </Group>
    </section>
  );
}
