// Transcript.tsx's 来源: the sources a reply cites, and a cited file or 知识库 passage shown in a dialog.
import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRight } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Button } from "@/shared/ui";
import { youziApi, type Source } from "./api";
import { openFile } from "./Files";
import { openKnowledge } from "./Knowledge";
import { showDialog } from "@/shared/dialog";

/** Under a reply: the sources its text cites, by number (folded until opened). */
export function SourceList(props: { sources: Source[]; onOpen: (s: Source) => void }) {
  if (!props.sources.length) return null;
  return (
    <details className="group/sources mt-2 max-w-full text-xs" data-find-skip>
      <summary className="inline-flex cursor-default list-none items-center gap-1 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="transition-transform duration-150 group-open/sources:rotate-90" />
        来源 · {props.sources.length}
      </summary>
      <div className="mt-1 flex max-w-full flex-col items-start gap-0.5">
        {props.sources.map((s) => (
          <button
            key={s.n}
            type="button"
            onClick={() => props.onOpen(s)}
            className="flex max-w-full items-baseline gap-1.5 rounded-control text-left text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            <span className="shrink-0 rounded-full bg-muted px-1.5 tabular-nums">{s.n}</span>
            <span className="min-w-0 truncate">
              {s.detail && <span>{s.detail}：</span>}
              {s.title}
            </span>
          </button>
        ))}
      </div>
    </details>
  );
}

/** A cited file or 知识库 passage: its text, and the whole file (a 知识库 one opens where it lives). */
export function PassageDialog(props: { source: Source; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const toast = useToast();
  useEffect(() => {
    showDialog(ref.current);
  }, []);
  const s = props.source;
  return (
    <dialog
      ref={ref}
      aria-label={s.title}
      onCancel={(e) => {
        e.preventDefault();
        props.onClose();
      }}
      onClick={(e) => e.target === ref.current && props.onClose()}
      className="m-auto h-fit max-h-[80vh] w-[560px] max-w-[calc(100vw-32px)] rounded-card border bg-popover p-5 text-foreground shadow-xl backdrop:bg-black/30"
    >
      <p className="text-base font-bold">{s.title}</p>
      {s.pdfPage != null ? (
        <PdfPageView source={s as Source & { pdfPage: number }} />
      ) : (
        <p className="selectable -m-1 mt-3 max-h-[56vh] overflow-y-auto p-1 font-reading text-sm leading-relaxed whitespace-pre-wrap">{s.content}</p>
      )}
      <div className="mt-4 flex justify-end gap-2">
        {s.kbSource != null ? (
          <Button onClick={() => openKnowledge(s.kbSource!, s.kbPath ?? "", toast)}>{s.kbPath ? "打开文件" : "打开网页"}</Button>
        ) : (
          s.artifactId != null && <Button onClick={() => openFile(s.artifactId!, toast)}>打开文件</Button>
        )}
        <Button variant="primary" onClick={props.onClose}>
          关闭
        </Button>
      </div>
    </dialog>
  );
}

/** A cited PDF page (pdf_* tools): the page itself, drawn now, with what pdf_find matched marked; the text given under it. */
function PdfPageView(props: { source: Source & { pdfPage: number } }) {
  const s = props.source;
  const page = useQuery({ queryKey: ["youzi", "pdfPage", s.artifactId, s.kbSource, s.kbPath, s.pdfPage, s.pdfRects], queryFn: () => youziApi.pdfPage(s), staleTime: Infinity, retry: false });
  const label = page.data?.label ?? s.pdfLabel;
  return (
    <div className="-m-1 mt-3 max-h-[64vh] overflow-y-auto p-1">
      <p className="text-xs text-muted-foreground">
        第 {s.pdfPage} 页{label && label !== String(s.pdfPage) ? ` · ${label}` : ""}
      </p>
      {page.data ? (
        <div className="relative mt-2 overflow-clip rounded-control border">
          <img src={page.data.image} alt={`第 ${s.pdfPage} 页`} className="block w-full" />
          {page.data.boxes.map(([x, y, w, h], i) => (
            <span key={i} className="pointer-events-none absolute bg-[var(--color-marker)] opacity-50 mix-blend-multiply" style={{ left: `${x * 100}%`, top: `${y * 100}%`, width: `${w * 100}%`, height: `${h * 100}%` }} />
          ))}
        </div>
      ) : (
        <p className="mt-2 text-sm text-muted-foreground">{page.isError ? `这一页画不出来：${errorText(page.error)}` : "正在画这一页…"}</p>
      )}
      {s.content && <p className="selectable mt-3 font-reading text-sm leading-relaxed whitespace-pre-wrap text-muted-foreground">{s.content}</p>}
    </div>
  );
}
