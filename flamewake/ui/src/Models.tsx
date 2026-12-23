// What Flamewake thinks with: its own model with the Fireworks key, or a model of a provider set up in Flecten.
import { useState } from "react";
import { patch, setSetting, state, useStore, type ModelRef } from "./core";
import { Row } from "./ui";
import { useWords } from "./words";

/** The chosen model as Flecten lists it; nothing for the own way or a model that is gone. */
export const useChosen = () => useStore((s) => s.models.find((m) => m.provider === s.settings.model?.provider && m.model === s.settings.model.model));

/** Saves the choice. The last check spoke about the choice before, so it goes; the engine sends a new one. */
function pick(model: ModelRef | null) {
  const { key: _old, ...checks } = state.checks;
  patch({ checks });
  setSetting("model", model);
}

/** A long list opens at the chosen model. */
const showCurrent = (list: HTMLDivElement | null) => {
  const on = list?.querySelector<HTMLElement>('[aria-checked="true"]');
  if (list && on) list.scrollTop = on.offsetTop - (list.clientHeight - on.offsetHeight) / 2;
};

/** Providers as chips, then the models of the one looked at. Shared with the first evening. */
export function ModelChooser({ onPick }: { onPick?: () => void }) {
  const w = useWords();
  const models = useStore((s) => s.models);
  const current = useStore((s) => s.settings.model);
  const [looking, setLooking] = useState(current?.provider ?? null);
  const [find, setFind] = useState("");
  const providers = [...new Map(models.map((m) => [m.provider, m.providerName]))];
  const list = models.filter((m) => m.provider === looking);
  const q = list.length > 8 ? find.trim().toLowerCase() : "";
  const shown = list.filter((m) => m.name.toLowerCase().includes(q) || m.model.toLowerCase().includes(q));
  const choose = (model: ModelRef | null) => { pick(model); onPick?.(); };
  return (
    <div className="chooser">
      <div className="mics" role="radiogroup" aria-label={w.settings.model}>
        <button type="button" role="radio" aria-checked={looking === null} onClick={() => { setLooking(null); choose(null); }}>{w.settings.modelBuiltIn}</button>
        {providers.map(([id, name]) => <button key={id} type="button" role="radio" aria-checked={looking === id} onClick={() => { setLooking(id); setFind(""); }}>{name}</button>)}
      </div>
      {!models.length && <p className="row-lead">{w.settings.modelNone}</p>}
      {list.length > 8 && (
        <div className="note-add">
          <input value={find} onChange={(e) => setFind(e.target.value)} placeholder={w.settings.modelFind} aria-label={w.settings.modelFind} autoComplete="off" spellCheck={false} />
        </div>
      )}
      {shown.length > 0 && (
        <div className="models" role="radiogroup" aria-label={shown[0]!.providerName} key={looking} ref={showCurrent}>
          {shown.map((m) => (
            <button key={m.model} type="button" role="radio" title={m.name} aria-checked={current?.provider === m.provider && current.model === m.model} onClick={() => choose({ provider: m.provider, model: m.model })}>{m.name}</button>
          ))}
        </div>
      )}
      {q && !shown.length && <p className="row-lead" role="status">{w.settings.modelNotFound}</p>}
    </div>
  );
}

export function ModelRow() {
  const w = useWords();
  const current = useStore((s) => s.settings.model);
  const key = useStore((s) => s.settings.key);
  const flash = useStore((s) => s.flash.model);
  const check = useStore((s) => s.checks.key);
  const chosen = useChosen();
  const [open, setOpen] = useState(false);
  const failed = current && check && !check.ok && check.progress >= 1 ? check.text : undefined;
  const ok = current ? chosen && !failed : key;
  return (
    <Row title={w.settings.model} lead={w.settings.modelLead} flash={flash} note={current && !chosen ? w.settings.modelGone : failed} wide={open}>
      {open ? (
        <div className="key-change">
          <ModelChooser onPick={() => setOpen(false)} />
          <button type="button" className="textlink" onClick={() => setOpen(false)}>{w.close}</button>
        </div>
      ) : (
        <>
          <span className={"state model-now " + (ok ? "ok" : "no")}>
            <b>{current ? chosen?.name ?? current.model : w.settings.modelBuiltIn}</b>
            {chosen && <small>{chosen.providerName}</small>}
          </span>
          <button type="button" className="btn" onClick={() => setOpen(true)}>{w.settings.modelChange}</button>
        </>
      )}
    </Row>
  );
}
