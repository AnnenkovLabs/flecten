// What the system still has to allow: each with its button and a live state.
import { useEffect, useState } from "react";
import { send, useStore } from "./core";
import { Check } from "./icons";
import { useWords } from "./words";

export function usePerms() {
  // The key and the ears have their own places; the engine says what else this system wants.
  const perms = useStore((s) => s.perms);
  const checks = useStore((s) => s.checks);
  const ids = perms.filter((id) => id !== "key" && id !== "ears");
  const list = ids.join();
  useEffect(() => {
    const ask = () => ids.forEach((what) => send({ type: "check", what }));
    ask();
    const t = window.setInterval(ask, 2500);
    window.addEventListener("focus", ask);
    return () => { window.clearInterval(t); window.removeEventListener("focus", ask); };
  }, [list]);
  return { ids, checks, all: ids.every((id) => checks[id]?.ok) };
}

export function Perms() {
  const w = useWords();
  const { ids, checks } = usePerms();
  // Pressed, and neither done nor answered with what went wrong.
  const [asked, setAsked] = useState<Record<string, boolean>>({});
  return (
    <ul className="perms">
      {ids.map((id) => {
        const c = checks[id];
        const [title, lead] = w.perms[id] ?? [id, ""];
        return (
          <li key={id} data-ok={c?.ok ? "yes" : c ? "no" : "wait"}>
            <span className="perm-mark" aria-hidden="true">{c?.ok ? <Check /> : null}</span>
            <span className="perm-text">
              <span className="row-title">{title}</span>
              <span className="row-lead">{c && !c.ok && c.text ? c.text : lead}</span>
            </span>
            <span className="perm-state">
              {!c || (asked[id] && !c.ok && !c.text) ? w.settings.allowing : c.ok ? w.settings.allowOk : (
                <button type="button" className="btn small" onClick={() => { setAsked({ ...asked, [id]: true }); send({ type: "fix", what: id }); }}>{w.settings.allowButton}</button>
              )}
            </span>
          </li>
        );
      })}
    </ul>
  );
}
