// Side-panel drafts that follow the record underneath: when the seed changes while the panel is open (柚子 card, ⌘Z, 速记, sweep), every field the user has not touched takes the new value; touched fields keep theirs. Compared by JSON, so a re-created equal seed does nothing.
import { useCallback, useState, type Dispatch, type SetStateAction } from "react";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const plain = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** Field by field: untouched (draft == prev seed) → next seed; touched → draft. `deep` also walks plain-object fields (arrays always whole). */
export function rebase<T extends object>(draft: T, prev: T, next: T, deep = false): T {
  const out = { ...draft } as Record<string, unknown>;
  const d = draft as Record<string, unknown>;
  const p = prev as Record<string, unknown>;
  const n = next as Record<string, unknown>;
  for (const k of new Set([...Object.keys(d), ...Object.keys(p), ...Object.keys(n)])) {
    if (same(d[k], p[k])) out[k] = n[k];
    else if (deep && plain(d[k]) && plain(p[k]) && plain(n[k])) out[k] = rebase(d[k], p[k], n[k], true);
  }
  return out as T;
}

type State<T> = { d: T; seed: T; key: string };

/** [draft, setDraft]; `dirty` stays the caller's `JSON(draft) != JSON(seed)`. */
export function useFollowingDraft<T extends object>(seed: T, deep = false): [T, Dispatch<SetStateAction<T>>] {
  const [s, setS] = useState<State<T>>(() => ({ d: seed, seed, key: JSON.stringify(seed) }));
  const key = JSON.stringify(seed);
  let cur = s;
  if (key !== s.key) {
    cur = { d: rebase(s.d, s.seed, seed, deep), seed, key };
    setS(cur);
  }
  const setD = useCallback<Dispatch<SetStateAction<T>>>((a) => setS((x) => ({ ...x, d: typeof a === "function" ? (a as (p: T) => T)(x.d) : a })), []);
  return [cur.d, setD];
}
