// The native view lies above the webview. Its placeholder tracks the layout every frame, and holds its picture
// while a web dialog or floating control overlaps it. Cover commands go in order, with only the latest picture shown.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

const mock = import.meta.env.DEV && new URLSearchParams(location.search).has("mock");

export function NativeBody({ open }: { open: number }) {
  const box = useRef<HTMLDivElement>(null);
  const [picture, setPicture] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [frozen, setFrozen] = useState(false);
  useEffect(() => {
    let live = true;
    let frame = 0;
    let last = "";
    let desired = false;
    let covered = false;
    let covering = false;
    const cover = async () => {
      if (covering || !live) return;
      covering = true;
      try {
        while (live && covered !== desired) {
          const on = desired;
          const png = await invoke<string | null>("native_cover", { open, on });
          covered = on;
          if (live && desired === on) setPicture(on && png ? (png.startsWith("data:") ? png : `data:image/png;base64,${png}`) : null);
        }
      } catch (e) { console.error(e); }
      finally { covering = false; }
    };
    const tick = () => {
      if (!live) return;
      const el = box.current!;
      const r = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      const hidden = !el.isConnected || !el.getClientRects().length || style.visibility === "hidden" || style.display === "none";
      const x = Math.max(0, r.left), y = Math.max(0, r.top);
      const w = hidden ? 0 : Math.max(0, Math.min(r.right, innerWidth) - x);
      const h = hidden ? 0 : Math.max(0, Math.min(r.bottom, innerHeight) - y);
      const key = [x, y, w, h].join(",");
      if (key !== last) {
        last = key;
        void invoke("native_frame", { open, x, y, w, h }).catch(console.error);
      }
      const overlap = (a: Element) => {
        const b = a.getBoundingClientRect();
        return getComputedStyle(a).visibility !== "hidden" && b.left < x + w && b.right > x && b.top < y + h && b.bottom > y && b.width > 0 && b.height > 0;
      };
      const want = w > 0 && h > 0 && (
        [...document.querySelectorAll("dialog[open], [popover]:popover-open, .pm-float, [role=menu]")].some((a) => !el.contains(a) && overlap(a)) ||
        [[.2, .2], [.8, .2], [.5, .5], [.2, .8], [.8, .8]].some(([a, b]) => {
          const hit = document.elementFromPoint(x + w * a, y + h * b);
          return hit !== null && !el.contains(hit);
        })
      );
      if (desired !== want) {
        desired = want;
        if (!desired) setPicture(null);
      }
      void cover();
      frame = requestAnimationFrame(tick);
    };
    const theme = () => void invoke("native_theme", { dark: document.documentElement.dataset.theme === "dark" }).catch(console.error);
    const observer = new MutationObserver(theme);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    theme();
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
      cancelAnimationFrame(frame);
      observer.disconnect();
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
      {picture && <img alt="" src={picture} className="pointer-events-none absolute inset-0 h-full w-full" />}
    </div>
  );
}
