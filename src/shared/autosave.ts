// A draft saved when asked (a field left, a pick made) and when it goes away (switching to another, closing): the
// editors of 提示词模板 (handbook/PromptTemplates.tsx, the 速记小窗's), 子对话模板. Unchanged since the last save: nothing
// is sent; `skip`: not saved as it is (an empty name). `save` rejecting = not saved (the next flush tries again; the hook
// swallows the rejection, `save` reports it itself). Saves run one after another; a value already queued is not queued
// twice. `initial` changing underneath re-seeds a clean draft (the 速记小窗's editor lives on while hidden).
import { useEffect, useRef, useState } from "react";

export function useAutosave<T>(initial: T, save: (v: T) => Promise<unknown> | void, skip?: (v: T) => boolean) {
  const [value, setValue] = useState(initial);
  const latest = useRef(value);
  latest.current = value;
  // the last seed or resolved save; the one last queued; how many are queued or running
  const saved = useRef(JSON.stringify(initial));
  const queued = useRef<string | null>(null);
  const busy = useRef(0);
  const chain = useRef<Promise<boolean>>(Promise.resolve(true));
  // the unmount save reads these: the last render's
  const fns = useRef({ save, skip });
  fns.current = { save, skip };
  /** whether the last queued save went through (nothing to send counts as yes) */
  const flush = (v: T = latest.current): Promise<boolean> => {
    const json = JSON.stringify(v);
    if (json === saved.current || fns.current.skip?.(v)) return chain.current;
    if (busy.current > 0 && json === queued.current) return chain.current;
    queued.current = json;
    busy.current++;
    chain.current = chain.current.then(async () => {
      try {
        if (json !== saved.current) await fns.current.save(v);
        saved.current = json;
        return true;
      } catch {
        if (queued.current === json) queued.current = null;
        return false;
      } finally {
        busy.current--;
      }
    });
    return chain.current;
  };
  useEffect(() => () => void flush(), []); // eslint-disable-line react-hooks/exhaustive-deps
  const initialJson = JSON.stringify(initial);
  const seen = useRef(initialJson);
  const fresh = useRef(initial);
  fresh.current = initial;
  useEffect(() => {
    if (initialJson === seen.current) return;
    seen.current = initialJson;
    const clean = busy.current === 0 && JSON.stringify(latest.current) === saved.current;
    if (clean || (busy.current === 0 && JSON.stringify(latest.current) === initialJson)) saved.current = initialJson;
    if (clean) setValue(fresh.current);
  }, [initialJson]);
  return { value, setValue, flush };
}
