// Leaving a page that holds unsaved edits asks first (requirements「界面外框」, 2026-12-13 我定): only the page in front
// is mounted (Desk.tsx), so whatever takes it away drops its drafts. A draft's holder says so with `useLeaveGuard`
// (side panels through `usePanelSelection`, 呦呦漫游's editors and 资源库 panel, 念念不忘's new note and the note being
// edited, 「记一条」's box, 定时任务's editor, Rater's 速查卡, 导入账单's row); one-line fields (a quick-add title, a key
// being typed, a chat box) don't. The ways out ask here:
// - the tabs (tabs.tsx: another page, the desk, closing the page, ‹ ›) wrap what they do in `leave`;
// - every other navigation to another path (links inside pages, the folder tabs, a page's own sub-page switch) goes
//   through the router's navigator, which `LeaveGate` wraps.
// Editors register a saver: navigation waits for the saved text, or asks before dropping it. A second way out
// during the handshake is ignored. Quit saves what the page holds before the native side decides whether to exit.
import { useContext, useEffect, useMemo, useRef, type ReactNode } from "react";
import { UNSAFE_NavigationContext as NavigationContext, useLocation, type To } from "react-router";
import { DISCARD, useConfirm } from "@/shared/feedback";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { LeaveProtocol, saveAll, type LeaveSaver } from "./leaveProtocol";

const guards = new Set<() => boolean>();
let asker: (() => Promise<boolean>) | null = null;
let asking = false;
/** Inside a way out the user already agreed to (the tabs change their state, then navigate: asked once). */
let passing = false;
const protocol = new LeaveProtocol();
let quitPending = false;
export const leaveBusy = () => quitPending || (protocol.busy && !protocol.passing);

export function useLeaveSave(saver: LeaveSaver) {
  const now = useRef(saver);
  now.current = saver;
  useEffect(() => {
    const entry: LeaveSaver = { native: saver.native, leave: () => now.current.leave(), stay: () => now.current.stay(), drop: () => now.current.drop() };
    protocol.savers.add(entry);
    return () => void protocol.savers.delete(entry);
  }, []);
}

/** Something on the page in front would be lost by leaving it. */
export const unsaved = () => [...guards].some((g) => g());

/** `dirty()` is read when something is about to take this component away. */
export function useLeaveGuard(dirty: () => boolean) {
  const now = useRef(dirty);
  now.current = dirty;
  useEffect(() => {
    const g = () => now.current();
    guards.add(g);
    return () => void guards.delete(g);
  }, []);
}

/** 「放弃没有保存的修改？」: false while it is already being asked (and outside the app's frame). */
export function askDiscard(): Promise<boolean> {
  if (asking || quitPending || !asker) return Promise.resolve(false);
  asking = true;
  return asker().then(
    (ok) => ((asking = false), ok),
    () => (asking = false),
  );
}

/** The page drawn anew (a hidden window draws no frames: a moment will do). */
const twoFrames = () => new Promise<void>((resolve) => {
  if (!document.hidden) requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  window.setTimeout(resolve, 200);
});

/** Runs `go` (a way out of the page): at once when nothing is unsaved, else once the user agreed to drop it. */
export function leave(go: () => void | Promise<void>) {
  if (passing || protocol.passing) return go();
  if (leaveBusy()) return Promise.resolve(false);
  if (protocol.savers.size) {
    return protocol.run(go, unsaved, askDiscard, twoFrames).catch((e) => { console.error(e); return false; });
  }
  if (!asker || !unsaved()) return go();
  void askDiscard().then((ok) => {
    if (!ok) return;
    passing = true;
    try {
      go();
    } finally {
      passing = false;
    }
  });
}

/** Around the routes: holds the question and guards navigation to another path. */
export function LeaveGate(props: { children: ReactNode }) {
  const nav = useContext(NavigationContext);
  const path = useLocation().pathname;
  const here = useRef(path);
  here.current = path;
  const [confirm, dialog] = useConfirm();
  useEffect(() => {
    asker = () => confirm(DISCARD);
    return () => {
      asker = null;
    };
  }, [confirm]);
  useEffect(() => {
    let live = true;
    let quitting: { savers: LeaveSaver[] } | null = null;
    const offs = Promise.all([
      listen<{ n: number }>("quit-save", async ({ payload: { n } }) => {
        if (!live) return;
        const batch: { savers: LeaveSaver[] } = { savers: [] };
        quitting = batch;
        quitPending = true;
        const save = async () => {
          if (asking || (await protocol.saving) === false || quitting !== batch) return false;
          batch.savers = [...protocol.savers].filter((s) => !s.native);
          const results = await saveAll(batch.savers);
          if (quitting !== batch) await Promise.allSettled(batch.savers.map(async (s) => s.stay()));
          return results.every((r) => r === "ok");
        };
        // The native side waits five seconds. A hidden WebKit window may throttle timers to one second.
        let timer: number | undefined;
        const ok = await Promise.race([
          save().catch((e) => { console.error(e); return false; }),
          new Promise<boolean>((r) => { timer = window.setTimeout(() => r(false), 3000); }),
        ]);
        window.clearTimeout(timer);
        if (quitting === batch) await invoke("quit_saved", { n, ok }).catch(console.error);
      }),
      listen("quit-stay", () => {
        if (!live) return;
        const batch = quitting;
        quitting = null;
        quitPending = false;
        for (const s of batch?.savers ?? []) void s.stay();
      }),
    ]);
    void offs.then(() => live && invoke("quit_listen")).catch(console.error);
    return () => { live = false; quitPending = false; quitting = null; void offs.then((fs) => fs.forEach((f) => f())).catch(console.error); };
  }, []);
  const value = useMemo(() => {
    const n = nav.navigator;
    // `to` comes resolved (useNavigate); the hash part of a string would be a path of its own, not ours
    const pathOf = (to: To) => (typeof to === "string" ? to.split(/[?#]/)[0] : to.pathname) || here.current;
    const guarded = (real: typeof n.push): typeof n.push => (to, state, opts) => (pathOf(to) === here.current ? real(to, state, opts) : leave(() => real(to, state, opts)));
    // the methods one by one: the history object's `location` / `action` are getters a spread would freeze
    return { ...nav, navigator: { createHref: n.createHref, encodeLocation: n.encodeLocation, go: n.go, push: guarded(n.push), replace: guarded(n.replace) } };
  }, [nav]);
  return (
    <NavigationContext.Provider value={value}>
      {props.children}
      {dialog}
    </NavigationContext.Provider>
  );
}
