// 柚子 → 手册 → MCP (2.0 P9): the read-only pomelo-mcp that local agents (Claude Code) start over stdio. The switch,
// the line to register it, which modules it may read now (Rust follows 隐私's 发给云端 and hidden modules), recent reads.
// The switch is a setting (not undoable); the rules live in Rust.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Check, Copy, EyeOff, Lock, TriangleAlert, type IconType } from "@/shared/icons";
import { IconButton, Switch } from "@/shared/ui";
import { Row, Section } from "@/settings/layout";
import { youziApi, type McpInfo, type McpRead } from "@/modules/youzi/api";

const MCP_KEY = ["youzi", "mcp"];

const STATE: Record<McpRead["state"], { label: string; icon: IconType; className: string; color?: string }> = {
  ok: { label: "读了", icon: Check, className: "text-muted-foreground" },
  blocked: { label: "挡住", icon: Lock, className: "", color: "var(--status-doing-fg)" },
  off: { label: "没开", icon: EyeOff, className: "", color: "var(--status-doing-fg)" },
  failed: { label: "出错", icon: TriangleAlert, className: "text-destructive" },
};

function ReadState(props: { state: McpRead["state"] }) {
  const s = STATE[props.state];
  const Icon = s.icon;
  return (
    <span className={`pm-tip-host inline-flex shrink-0 ${s.className}`} style={s.color ? { color: s.color } : undefined} aria-label={s.label}>
      <Icon size={14} />
      <Tip>{s.label}</Tip>
    </span>
  );
}

export function McpChapter() {
  const qc = useQueryClient();
  const toast = useToast();
  const info = useQuery({ queryKey: MCP_KEY, queryFn: youziApi.mcp, refetchInterval: 5000, refetchOnWindowFocus: true, staleTime: 0 }).data;
  if (!info) return null;
  const fail = (e: unknown) => toast(errorText(e), "error");
  const set = (on: boolean) => {
    qc.setQueryData<McpInfo>(MCP_KEY, { ...info, enabled: on });
    void youziApi.mcpSet(on).then(() => qc.invalidateQueries({ queryKey: MCP_KEY }), (e) => (fail(e), void qc.invalidateQueries({ queryKey: MCP_KEY })));
  };
  const copy = () => void youziApi.copy(info.line).then(() => toast("已复制"), fail);
  return (
    <>
      <Section title="pomelo-mcp" actions={<Switch label="打开" checked={info.enabled} onChange={set} />}>
        <Row label="登记" actions={<IconButton label="复制" onClick={copy}><Copy size={14} /></IconButton>}>
          <code className="selectable block rounded-control bg-muted px-3 py-2 font-mono text-xs break-words">{info.line}</code>
        </Row>
        <Row label="能读">
          {info.modules.length ? (
            <div className={`flex flex-wrap gap-1.5 transition-opacity duration-150 ${info.enabled ? "" : "opacity-50"}`}>
              {info.modules.map((m) => (
                <span key={m} className="pm-chip pm-cat-mint whitespace-nowrap">
                  {m}
                </span>
              ))}
            </div>
          ) : (
            <span className="text-muted-foreground">—</span>
          )}
        </Row>
      </Section>
      {info.log.length > 0 && (
        <Section title="最近">
          <ul className="text-sm">
            {info.log.map((r, i) => (
              <li key={`${r.at}:${i}`} className="flex min-h-10 items-center gap-4 border-b px-4 py-2 last:border-b-0">
                <span className="w-24 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{r.at.slice(5, 16)}</span>
                <span className={`min-w-0 flex-1 truncate ${r.state === "ok" ? "" : "text-muted-foreground"}`}>{r.label}</span>
                <span className="shrink-0 font-mono text-xs text-muted-foreground">{r.tool}</span>
                <ReadState state={r.state} />
              </li>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}
