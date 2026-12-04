// 柚子 in its notepad, left of the input (2.0 P3, placement B; only on the 柚子 page): its face follows what it is doing
// in the main conversation (thinking, looking things up, writing, waiting for a card or an answer, a failed reply), the
// mood of its last reply for a while after, and is sleepy late at night — the page works the face out (YouziPage
// `pomeloFace`). Poked, it changes its face — and 5 pokes in 2.5 s make it dizzy (小彩蛋, with a note stuck beside it).
// The pomelo in the top bar follows each poke (the frame's `pomelo:face` cue).
import { useEffect, useRef, useState } from "react";
import { PomeloFace, type Face } from "@/app/Pomelo";
import { cheer } from "@/shared/cheer";
import { reducedMotion } from "@/shared/hand";

const POKED: Face[] = ["wow", "success", "wink", "surprised"];

export function BigPomelo(props: { face: Face; size: number }) {
  const [poked, setPoked] = useState<Face | null>(null);
  const [dizzy, setDizzy] = useState(false);
  const pokes = useRef<number[]>([]);
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  const show = (face: Face, ms: number) => {
    setPoked(face);
    window.dispatchEvent(new CustomEvent("pomelo:face", { detail: { face, ms } }));
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setPoked(null);
      setDizzy(false);
    }, ms);
  };
  const w = Math.round(props.size * 1.1);
  return (
    <div className="yz-pomelo" data-face={props.face}>
      <button
        type="button"
        aria-label="戳一下柚子"
        className="pm-press"
        onClick={(e) => {
          if (dizzy) return;
          const now = Date.now();
          pokes.current = pokes.current.filter((t) => now - t < 2500).concat(now);
          if (pokes.current.length >= 5) {
            pokes.current = [];
            setDizzy(!reducedMotion());
            show("error", 2200);
            const r = e.currentTarget.getBoundingClientRect();
            cheer("别戳啦，晕了…", r.right + 90, r.top + 40);
            return;
          }
          show(POKED[pokes.current.length % 4], 1000);
        }}
      >
        <PomeloFace face={poked ?? props.face} size={props.size} dizzy={dizzy} />
      </button>
      <svg width={w} height={14} aria-hidden>
        <ellipse cx={w / 2} cy={7} rx={w * 0.44} ry={5} />
      </svg>
    </div>
  );
}
