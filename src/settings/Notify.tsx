// 系统通知 (rules in Rust notify.rs): one row per kind — its switch and, for the three daily ones, its own time of day
// (定时任务 follows each task's own time). Only the installed app posts; other copies keep the settings.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { api, type NotifyKinds, type NotifySettings } from "@/shared/ipc";
import { Button, Switch, TextInput } from "@/shared/ui";
import { Row, Section } from "@/shared/sections";

const KEY = ["app", "notify"];

const KINDS: { key: keyof NotifyKinds; label: string; help: string; daily: boolean }[] = [
  { key: "todo", label: "一步一步", help: "今天到期和过期的待办", daily: true },
  { key: "jobs", label: "投石问路", help: "等回音满 14 天的投递", daily: true },
  { key: "days", label: "来日方长", help: "要提醒的日子和过期证件", daily: true },
  { key: "schedule", label: "定时任务", help: "写好或没写成时弹", daily: false },
];

/** HH:MM, saved on blur / Enter (and when removed while focused: WebKit fires no blur then); Esc puts the saved one back. */
function TimeField(props: { label: string; value: string; disabled: boolean; onSave: (v: string) => Promise<unknown> }) {
  const [at, setAt] = useState(props.value);
  // the text and saved value as of now, for the unmount flush and for Esc → blur in the same event
  const live = useRef({ at: props.value, value: props.value, save: props.onSave });
  live.current.value = props.value;
  live.current.save = props.onSave;
  useEffect(() => {
    live.current.at = props.value;
    setAt(props.value);
  }, [props.value]);
  const commit = () => {
    const v = live.current.at.trim();
    if (v !== props.value) void props.onSave(v).catch(() => {
      live.current.at = props.value;
      setAt(props.value);
    });
  };
  useEffect(
    () => () => {
      const { at, value, save } = live.current;
      if (at.trim() !== value) void save(at.trim()).catch(() => {});
    },
    [],
  );
  return (
    <TextInput
      aria-label={`${props.label} 每天几点`}
      value={at}
      maxLength={5}
      inputMode="numeric"
      disabled={props.disabled}
      onChange={(e) => {
        live.current.at = e.target.value;
        setAt(e.target.value);
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          live.current.at = props.value;
          setAt(props.value);
          e.currentTarget.blur();
        }
      }}
      className={`w-20 text-center tabular-nums ${props.disabled ? "opacity-40" : ""}`}
    />
  );
}

export function NotifySection() {
  const qc = useQueryClient();
  const toast = useToast();
  const { data } = useQuery({ queryKey: KEY, queryFn: api.notifySettings });
  // writes go one after another, each built from the latest state (`cur`: ours until the queue is empty), shown at once
  const cur = useRef<NotifySettings | undefined>(undefined);
  const pending = useRef(0);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  if (!pending.current) cur.current = data;
  if (!data) return null;
  const save = (change: (next: NotifySettings) => { kinds?: NotifyKinds; kind?: string; at?: string }, update: (s: NotifySettings) => NotifySettings) => {
    const next = update(cur.current ?? data);
    cur.current = next;
    qc.setQueryData(KEY, next);
    pending.current++;
    const run = queue.current.then(() => api.notifySet(change(next)));
    queue.current = run.catch(() => {});
    return run.then(
      () => void pending.current--,
      (e) => {
        pending.current--;
        toast(errorText(e), "error");
        void qc.invalidateQueries({ queryKey: KEY }); // back to what is really saved
        throw e;
      },
    );
  };
  const flip = (k: keyof NotifyKinds, on: boolean) => {
    void save((n) => ({ kinds: n.kinds }), (s) => ({ ...s, kinds: { ...s.kinds, [k]: on } })).catch(() => {});
  };
  return (
    <Section title="通知" help={data.posts ? undefined : "正式版才弹通知"}>
      {data.allowed === false && (
        <Row label="系统设置" actions={<Button onClick={() => void api.notifyOpenSystem().catch((e) => toast(errorText(e), "error"))}>打开系统设置</Button>}>
          <span className="text-muted-foreground">没允许发通知</span>
        </Row>
      )}
      {KINDS.map((k) => (
        <Row key={k.key} label={k.label} help={k.help}>
          <div className="flex items-center gap-4">
            <Switch label={k.label} checked={data.kinds[k.key]} onChange={(on) => flip(k.key, on)} />
            {k.daily && (
              <TimeField
                label={k.label}
                value={data.times[k.key] ?? "09:00"}
                disabled={!data.kinds[k.key]}
                onSave={(at) => save(() => ({ kind: k.key, at }), (s) => ({ ...s, times: { ...s.times, [k.key]: at } }))}
              />
            )}
          </div>
        </Row>
      ))}
    </Section>
  );
}
