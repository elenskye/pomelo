// 柚子 → 手册 → 服务, its MCP part (HandbookPage.tsx puts it under 本机服务 and 柚子的数据). 本地 MCP: the read-only pomelo-mcp that local agents (Claude Code, Muse Code) start over stdio — the
// switch, the lines to register it (one per Agent), 「发给 MCP」 per module (its own set, not 隐私's 发给云端; hidden modules
// aren't listed; both kinds share it). 云端 MCP (Rust mcp/remote.rs; only Muse may sign in): its own switch, the 域名 (the
// real app runs the tunnel), the address to give the client, who has signed in (断开), 连接 (opens the window for one
// sign-in; McpAsk asks with the pairing code). The first time on, the modules given are listed to confirm. 最近 (a box six rows high that scrolls): the
// calls, marked 本地 or 云端 (云端 writes too, Rust mcp/write.rs: 写了, 先问 = a delete waiting for a yes in its chat, 删了). Settings (not undoable); the rules live in Rust.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Bot, Check, CircleCheck, CircleQuestionMark, Copy, EyeOff, Globe, Hourglass, Link2, Lock, PenLine, Trash2, TriangleAlert, X, type IconType } from "@/shared/icons";
import { Modal } from "@/shared/Modal";
import { Button, IconButton, Switch, TextInput } from "@/shared/ui";
import { Row, Section } from "@/shared/sections";
import { youziApi, type CloudData, type McpInfo, type McpRead, type McpRemote } from "@/modules/youzi/api";
import { MCP_ASKS_KEY } from "@/modules/youzi/McpAsk";
import { Pick } from "@/modules/youzi/SideSetup";

const MCP_KEY = ["youzi", "mcp"];

const STATE: Record<McpRead["state"], { label: string; icon: IconType; className: string; color?: string }> = {
  ok: { label: "读了", icon: Check, className: "text-muted-foreground" },
  blocked: { label: "挡住", icon: Lock, className: "", color: "var(--status-doing-fg)" },
  off: { label: "没开", icon: EyeOff, className: "", color: "var(--status-doing-fg)" },
  failed: { label: "出错", icon: TriangleAlert, className: "text-destructive" },
  wrote: { label: "写了", icon: PenLine, className: "text-foreground" },
  asked: { label: "先问", icon: CircleQuestionMark, className: "", color: "var(--status-doing-fg)" },
  deleted: { label: "删了", icon: Trash2, className: "text-destructive" },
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

const REMOTE: Record<McpRemote["state"], { label: string; icon: IconType; color: string } | null> = {
  off: null,
  starting: { label: "连接中", icon: Hourglass, color: "var(--status-doing-fg)" },
  on: { label: "通了", icon: CircleCheck, color: "var(--status-done-fg)" },
  failed: { label: "不通", icon: TriangleAlert, color: "var(--destructive)" },
};

function RemoteState(props: { state: McpRemote["state"] }) {
  const s = REMOTE[props.state];
  if (!s) return null;
  const Icon = s.icon;
  return (
    <span className="pm-tip-host inline-flex shrink-0" style={{ color: s.color }} aria-label={s.label}>
      <Icon size={14} />
      <Tip>{s.label}</Tip>
    </span>
  );
}

function Via(props: { remote: boolean }) {
  const Icon = props.remote ? Globe : Bot;
  const label = props.remote ? "云端" : "本地";
  return (
    <span className="pm-tip-host inline-flex shrink-0 text-muted-foreground" aria-label={label}>
      <Icon size={14} />
      <Tip>{label}</Tip>
    </span>
  );
}

/** "12-09 14:32" from unix seconds. */
const when = (t: number) => {
  const d = new Date(t * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
};

/** The 域名, kept on Enter / leaving the field. */
function HostField(props: { value: string; onSave: (v: string) => void }) {
  const [text, setText] = useState(props.value);
  const [was, setWas] = useState(props.value);
  const sent = useRef<string | null>(null);
  if (props.value !== was) {
    setWas(props.value);
    setText(props.value);
    sent.current = null;
  }
  const save = () => {
    if (text.trim() === props.value) return;
    sent.current = text;
    props.onSave(text);
  };
  // the field going away while focused fires no blur
  const last = useRef({ save, text, sent });
  last.current = { save, text, sent };
  useEffect(() => () => (last.current.text !== last.current.sent.current ? last.current.save() : undefined), []);
  return (
    <TextInput
      aria-label="域名"
      className="font-mono text-xs"
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), save())}
    />
  );
}

/** 连接: opens the window for one sign-in; its seconds count down here (the sign-in itself asks in McpAsk). */
function PairButton(props: { left: number; onPair: () => void }) {
  const at = (secs: number) => (secs > 0 ? Date.now() + secs * 1000 : 0);
  const [end, setEnd] = useState(() => at(props.left));
  const [was, setWas] = useState(props.left);
  const [now, setNow] = useState(() => Date.now());
  if (props.left !== was) {
    setWas(props.left);
    setEnd(at(props.left));
  }
  const left = end ? Math.max(0, Math.ceil((end - now) / 1000)) : 0;
  useEffect(() => {
    if (!end) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [end]);
  if (left > 0)
    return (
      <span className="pm-tip-host inline-flex h-8 items-center gap-1.5 px-3 font-mono text-xs text-muted-foreground tabular-nums" aria-label="等登录">
        <Hourglass size={14} />
        {left}
        <Tip>等登录</Tip>
      </span>
    );
  return (
    <Button onClick={() => (setNow(Date.now()), setEnd(at(120)), props.onPair())}>
      <Link2 size={14} />
      连接
    </Button>
  );
}

function RemoteSection(props: { remote: McpRemote }) {
  const qc = useQueryClient();
  const toast = useToast();
  const r = props.remote;
  const [confirm, setConfirm] = useState<CloudData[] | null>(null);
  const fail = (e: unknown) => toast(errorText(e), "error");
  const done = () => void qc.invalidateQueries({ queryKey: MCP_KEY }).then(() => qc.invalidateQueries({ queryKey: MCP_ASKS_KEY }));
  // a sign-in that came while the 手册 is open (the event brings it too)
  const asking = r.asks.map((a) => a.id).join();
  useEffect(() => void qc.invalidateQueries({ queryKey: MCP_ASKS_KEY }), [asking, qc]);
  const set = (on: boolean, confirmed?: boolean) => {
    if (!on || confirmed) qc.setQueryData<McpInfo>(MCP_KEY, (i) => (i ? { ...i, remote: { ...i.remote, on, state: on ? "starting" : "off" } } : i));
    void youziApi.mcpRemoteSet(on, confirmed).then((ask) => (ask ? setConfirm(ask) : (setConfirm(null), done())), (e) => (fail(e), done()));
  };
  const host = (v: string) => void youziApi.mcpRemoteHost(v).then(done, (e) => (fail(e), done()));
  const pair = () => void youziApi.mcpPair().then(done, (e) => (fail(e), done()));
  const revoke = (id: string) => void youziApi.mcpRevoke(id).then(done, fail);
  const copy = () => void youziApi.copy(r.url).then(() => toast("已复制"), fail);
  return (
    <Section title="云端 MCP" actions={<span className="flex items-center gap-3"><RemoteState state={r.state} /><Switch label="打开" checked={r.on} disabled={r.tunnel && !r.host} onChange={(on) => set(on)} /></span>}>
      {confirm && (
        <Modal title="给云端" error={null} cancelLabel="取消" submitLabel="打开" onClose={() => setConfirm(null)} onSubmit={(e) => (e.preventDefault(), set(true, true))}>
          {confirm.length ? (
            <ul className="flex flex-wrap gap-1.5">
              {confirm.map((m) => (
                <li key={m.module} className="rounded-control bg-accent px-2 py-1 text-sm text-accent-foreground">
                  {m.label}
                </li>
              ))}
            </ul>
          ) : (
            <EyeOff size={16} className="text-muted-foreground" aria-label="没有" />
          )}
        </Modal>
      )}
      {r.tunnel && (
        <Row label="域名">
          <HostField value={r.host} onSave={host} />
        </Row>
      )}
      {r.url && (
        <Row label="地址" actions={<IconButton label="复制" onClick={copy}><Copy size={14} /></IconButton>}>
          <code className="selectable block rounded-control bg-muted px-3 py-2 font-mono text-xs break-words">{r.url}</code>
        </Row>
      )}
      {r.error && (
        <Row label="出错">
          <p className="selectable text-xs whitespace-pre-wrap text-destructive">{r.error}</p>
        </Row>
      )}
      {(r.grants.length > 0 || r.state === "on") && (
        <Row label="已连" actions={r.state === "on" && <PairButton left={r.pair} onPair={pair} />}>
          <ul className="text-sm">
            {r.grants.map((g) => (
              <li key={g.id} className="flex min-h-8 items-center gap-4">
                <span className="min-w-0 flex-1 truncate">{g.name}</span>
                <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{when(g.used)}</span>
                <IconButton label={g.name} tip="断开" onClick={() => revoke(g.id)}>
                  <X size={14} />
                </IconButton>
              </li>
            ))}
          </ul>
        </Row>
      )}
    </Section>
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
  const rule = (m: CloudData) => {
    qc.setQueryData<McpInfo>(MCP_KEY, { ...info, rules: info.rules.map((r) => (r.module === m.module ? { ...r, allowed: !m.allowed } : r)) });
    void youziApi.mcpRuleSet(m.module, !m.allowed).then(() => qc.invalidateQueries({ queryKey: MCP_KEY }), (e) => (fail(e), void qc.invalidateQueries({ queryKey: MCP_KEY })));
  };
  const copy = (line: string) => void youziApi.copy(line).then(() => toast("已复制"), fail);
  return (
    <>
      <Section title="本地 MCP" actions={<Switch label="打开" checked={info.enabled} onChange={set} />}>
        {info.lines.map((l) => (
          <Row key={l.agent} label={l.agent} actions={<IconButton label="复制" onClick={() => copy(l.line)}><Copy size={14} /></IconButton>}>
            <code className="selectable block rounded-control bg-muted px-3 py-2 font-mono text-xs break-words">{l.line}</code>
          </Row>
        ))}
        <Row label="发给 MCP">
          <div className={`flex flex-wrap gap-1.5 transition-opacity duration-150 ${info.enabled ? "" : "opacity-50"}`}>
            {info.rules.map((m) => (
              <Pick key={m.module} on={m.allowed} label={m.label} onClick={() => rule(m)} />
            ))}
          </div>
        </Row>
      </Section>
      <RemoteSection remote={info.remote} />
      {info.log.length > 0 && (
        <Section title="最近">
          <ul className="max-h-60 overflow-y-auto text-sm">
            {info.log.map((r, i) => (
              <li key={`${r.at}:${i}`} className="flex min-h-10 items-center gap-4 border-b px-4 py-2 last:border-b-0">
                <Via remote={r.via === "muse"} />
                <span className="w-24 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{r.at.slice(5, 16)}</span>
                <span className={`min-w-0 flex-1 truncate ${["ok", "wrote", "deleted"].includes(r.state) ? "" : "text-muted-foreground"}`}>{r.label}</span>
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
