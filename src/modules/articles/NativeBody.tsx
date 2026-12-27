// The native view lies above the webview. Its placeholder tracks the layout every frame, and holds its picture
// while a web dialog or floating control overlaps it. Cover commands go in order, with only the latest picture shown.
// Nothing flashes: the view hides once its picture is up and painted, and the picture goes once the view is back. What
// changes meanwhile (its look, its size, a drawing that came) is another picture (`again`).
// The notes in the corner (toasts) don't do that, somebody may be writing: the view leaves their place out (`holes`).
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Look2 } from "./types";
import { nativeLook } from "./nativeLook";

const mock = import.meta.env.DEV && new URLSearchParams(location.search).has("mock");

export function NativeBody({ open, look }: { open: number; look: Look2 }) {
  const box = useRef<HTMLDivElement>(null);
  const { size, leading, para, width, bar } = look;
  useEffect(() => {
    let last = "";
    const wear = () => {
      const now = nativeLook({ size, leading, para, width, bar }), key = JSON.stringify(now);
      if (key === last) return;
      last = key;
      void invoke("native_wear", { look: now }).then(() => again.current()).catch(console.error);
    };
    wear();
    const observer = new MutationObserver(wear);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-palette"] });
    return () => observer.disconnect();
  }, [open, size, leading, para, width, bar]);
  const [picture, setPicture] = useState<{ src: string; w: number } | null>(null);
  const again = useRef<() => void>(() => {});
  const [text, setText] = useState("");
  const [frozen, setFrozen] = useState(false);
  useEffect(() => {
    let live = true;
    let frame = 0;
    let last = "";
    let holes = "[]";
    let desired = false;
    let covered = false;
    let covering = false;
    let stale = false;
    let later: number | undefined;
    const painted = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    const cover = async () => {
      if (covering || !live) return;
      covering = true;
      try {
        while (live && (covered !== desired || (covered && stale))) {
          const on = desired;
          stale = false;
          const png = await invoke<string | null>("native_cover", { open, on });
          if (on && png) {
            const src = `data:image/png;base64,${png}`, img = new Image(), w = box.current?.clientWidth ?? 0;
            img.src = src;
            await img.decode().catch(() => {});
            if (!live) return;
            setPicture({ src, w });
            await painted();
          }
          if (on) await invoke("native_hide", { open });
          else {
            await painted();
            if (live && !desired) setPicture(null);
          }
          covered = on;
        }
      } catch (e) { console.error(e); }
      finally { covering = false; }
    };
    again.current = () => {
      stale = covered || covering;
      // (formulas and pictures in the new size come a little later)
      window.clearTimeout(later);
      if (stale) later = window.setTimeout(() => { stale = covered || covering; }, 400);
    };
    const tick = () => {
      if (!live || !box.current) return;
      const el = box.current;
      const r = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      const hidden = !el.isConnected || !el.getClientRects().length || style.visibility === "hidden" || style.display === "none";
      const x = Math.max(0, r.left), y = Math.max(0, r.top);
      const w = hidden ? 0 : Math.max(0, Math.min(r.right, innerWidth) - x);
      const h = hidden ? 0 : Math.max(0, Math.min(r.bottom, innerHeight) - y);
      const key = [x, y, w, h].join(",");
      if (key !== last) {
        last = key;
        void invoke("native_frame", { open, x, y, w, h }).then(() => again.current()).catch(console.error);
      }
      const overlap = (a: Element) => {
        const b = a.getBoundingClientRect();
        return getComputedStyle(a).visibility !== "hidden" && b.left < x + w && b.right > x && b.top < y + h && b.bottom > y && b.width > 0 && b.height > 0;
      };
      const want = w > 0 && h > 0 && (
        [...document.querySelectorAll("dialog[open], [popover]:popover-open, .pm-float, [role=menu], [role=dialog]")].some((a) => !el.contains(a) && overlap(a)) ||
        [[.2, .2], [.8, .2], [.5, .5], [.2, .8], [.8, .8]].some(([a, b]) => {
          const hit = document.elementFromPoint(x + w * a, y + h * b);
          return hit !== null && !el.contains(hit);
        })
      );
      desired = want;
      // (a note and what sticks out of it, its tape)
      const rects = [...document.querySelectorAll(".pm-toast, .pm-toast > *")].filter(overlap).map((a) => {
        const b = a.getBoundingClientRect();
        return [b.left - x, b.top - y, b.width, b.height].map(Math.round);
      });
      const cut = JSON.stringify(rects);
      if (cut !== holes) {
        holes = cut;
        void invoke("native_do", { open, what: { act: "holes", rects } }).catch(console.error);
      }
      void cover();
      frame = requestAnimationFrame(tick);
    };
    const focusWeb = (e: FocusEvent) => {
      const target = e.target;
      if (target instanceof HTMLElement && !box.current?.contains(target) && !target.closest("dialog") &&
          target.matches("input, textarea, [contenteditable=true], [contenteditable=plaintext-only]")) {
        void invoke("native_focus", { open, on: false }).catch(console.error);
      }
    };
    document.addEventListener("focusin", focusWeb);
    frame = requestAnimationFrame(tick);
    let poll: number | undefined;
    if (mock) {
      const read = () => void invoke<{ text: string; frozen: boolean }>("native_mock_read", { open }).then((v) => {
        if (live && v) { setText(v.text); setFrozen(v.frozen); }
      }).catch(console.error);
      read();
      poll = window.setInterval(read, 150);
    }
    return () => {
      live = false;
      if (holes !== "[]") void invoke("native_do", { open, what: { act: "holes", rects: [] } }).catch(console.error);
      cancelAnimationFrame(frame);
      window.clearTimeout(later);
      again.current = () => {};
      document.removeEventListener("focusin", focusWeb);
      window.clearInterval(poll);
    };
  }, [open]);
  return (
    <div ref={box} className="relative min-h-0 flex-1 overflow-hidden" onMouseDown={() => void invoke("native_focus", { open, on: true }).catch(console.error)}>
      {mock && <textarea aria-label="正文" className="h-full w-full resize-none bg-transparent p-5 outline-none" value={text} readOnly={frozen} onChange={(e) => {
        setText(e.target.value);
        void invoke("native_mock_edit", { open, text: e.target.value }).catch(console.error);
      }} />}
      {picture && <img alt="" src={picture.src} style={{ width: picture.w }} className="pointer-events-none absolute top-0 left-0 h-auto max-w-none" />}
    </div>
  );
}
