// A draft saved when asked (a field left, a pick made) and when it goes away (switching to another, closing): the
// editors of 提示词模板 (handbook/PromptTemplates.tsx, the 速记小窗's), 子对话模板. Unchanged since the last save: nothing
// is sent; `skip`: not saved as it is (an empty name).
import { useEffect, useRef, useState } from "react";

export function useAutosave<T>(initial: T, save: (v: T) => Promise<unknown> | void, skip?: (v: T) => boolean) {
  const [value, setValue] = useState(initial);
  const latest = useRef(value);
  latest.current = value;
  const saved = useRef(JSON.stringify(initial));
  // the unmount save reads these: the last render's
  const fns = useRef({ save, skip });
  fns.current = { save, skip };
  const flush = async (v: T = latest.current) => {
    const json = JSON.stringify(v);
    if (json === saved.current || fns.current.skip?.(v)) return;
    saved.current = json;
    await fns.current.save(v);
  };
  useEffect(() => () => void flush(), []); // eslint-disable-line react-hooks/exhaustive-deps
  return { value, setValue, flush };
}
