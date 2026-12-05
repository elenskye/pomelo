// 技能 (v0.4 phase 6 「插件库」; the 手册's 技能 chapter since 2.0 P1): the skills (rules in
// Rust skills/). Left the list, right the chosen one: what it does and sends, 启用 / 自动用, its
// keys (keychain only: shown as 已保存, never read back). 小工具 get their own group when one exists.
// Also here: the skills a draft asks for (chips above the input, the 联网 button), sent with it.
// 2.0 P8: each built-in has a SKILL.md (the 手册 prompt `skill.<key>`: what the model is told of it, mine to change); 我的
// are my own skills — a SKILL.md and the tools it ticks, 启用 / 自动用 like the others, 「/名字」 to ask for one.
import { Fragment, useEffect, useState, type CSSProperties, type FormEvent, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { X, RefreshCw, Plus, Trash2 } from "@/shared/icons";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, IconButton, Switch, TextInput } from "@/shared/ui";
import { HANDBOOK_KEY, SKILLS_KEY, youziApi, useSkills, type Skill, type SkillFlowNode, type SkillKey } from "./api";
import { PromptBody } from "./handbook/PromptEdit";

/** A new skill's SKILL.md. */
const NEW_SKILL = "---\nname: my-skill\ndescription: 什么时候用\n---\n\n怎么做";

/** 手册 → 技能 (the old 插件库): the skills on the left (内置, 我的), the chosen one on the right. */
export function SkillsChapter() {
  const qc = useQueryClient();
  const toast = useToast();
  const skills = useSkills().data ?? [];
  const [chosen, setChosen] = useState<string | null>(null);
  const shown = skills.find((s) => s.key === chosen) ?? skills[0];
  const create = () =>
    void youziApi.mySkillSave(null, NEW_SKILL.replace("my-skill", `my-skill-${skills.filter((s) => s.mine).length + 1}`), []).then(
      (key) => (void qc.invalidateQueries({ queryKey: SKILLS_KEY }), setChosen(key)),
      (e) => toast(errorText(e), "error"),
    );
  const row = (s: Skill) => (
    <button
      key={s.key}
      type="button"
      onClick={() => setChosen(s.key)}
      aria-current={s.key === shown?.key}
      className={`flex w-full items-center gap-2 rounded-control px-2 py-1.5 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${s.key === shown?.key ? "bg-accent" : "hover:bg-muted/70"} ${s.enabled ? "" : "text-muted-foreground"}`}
    >
      <span className="min-w-0 flex-1 truncate">{s.name}</span>
      {s.enabled && !s.ready && <span className="size-1.5 shrink-0 rounded-full bg-primary" aria-label="还缺 Key" />}
    </button>
  );
  const mine = skills.filter((s) => s.mine);
  return (
      <div className="flex min-h-0 flex-1 rounded-card border bg-card">
        <nav aria-label="技能" className="w-52 shrink-0 overflow-y-auto border-r px-3 py-3">
          <p className="px-2 pb-0.5 text-xs text-muted-foreground">内置</p>
          {skills.filter((s) => !s.mine).map(row)}
          <div className="flex items-center px-2 pt-3 pb-0.5">
            <p className="flex-1 text-xs text-muted-foreground">我的</p>
            <IconButton label="新建技能" tip="新建" onClick={create}>
              <Plus size={14} />
            </IconButton>
          </div>
          {mine.map(row)}
        </nav>
        <div className="min-w-0 flex-1 overflow-y-auto px-6 py-5">{shown && (shown.mine ? <MySkillPane key={shown.key} skill={shown} onDeleted={() => setChosen(null)} /> : <SkillPane skill={shown} />)}</div>
      </div>
  );
}

function Switches(props: { skill: Skill }) {
  const s = props.skill;
  const qc = useQueryClient();
  const toast = useToast();
  const set = (p: { enabled?: boolean; auto?: boolean }) =>
    void youziApi.skillSet(s.key, p.enabled ?? null, p.auto ?? null).then(
      (list) => qc.setQueryData(SKILLS_KEY, list),
      (e) => toast(errorText(e), "error"),
    );
  return (
    <div className="flex flex-col gap-2.5 border-t pt-4">
      <label className="flex items-center justify-between gap-4">
        <span>启用</span>
        <Switch label="启用" checked={s.enabled} onChange={(v) => set({ enabled: v })} />
      </label>
      <label className={`flex items-center justify-between gap-4 ${s.enabled ? "" : "opacity-50"}`}>
        <span>自动用</span>
        <Switch label="自动用" checked={s.auto} onChange={(v) => s.enabled && set({ auto: v })} />
      </label>
    </div>
  );
}

function SkillPane(props: { skill: Skill }) {
  const s = props.skill;
  const md = useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook }).data?.prompts.find((p) => p.key === `skill.${s.key}`);
  return (
    <div className="flex flex-col gap-4 text-sm">
      <div className="flex items-baseline gap-2">
        <p className="text-base font-bold">{s.name}</p>
        <span className="rounded-control bg-muted px-1.5 text-xs text-muted-foreground">{s.command}</span>
        {s.problem && <span className="text-xs text-destructive">{s.problem}</span>}
      </div>
      <FlowChart flow={s.flow} />
      <div className="flex max-w-lg flex-col gap-4">
        <ul className="list-disc space-y-1 pl-5 leading-relaxed">{s.features.map((f) => <li key={f}>{f}</li>)}</ul>
        <Switches skill={s} />
        {s.usesContact && <ContactField value={s.contact} />}
        {s.keys.map((k) => (
          <KeyField key={k.account} spec={k} />
        ))}
      </div>
      {md && (
        <div className="flex max-w-2xl flex-col gap-1.5 border-t pt-4">
          <span className="text-xs text-muted-foreground">SKILL.md</span>
          <PromptBody prompt={md} />
        </div>
      )}
    </div>
  );
}

/** One of mine: SKILL.md (saved when it loses focus), the tools it ticks, 启用 / 自动用, delete. */
function MySkillPane(props: { skill: Skill; onDeleted: () => void }) {
  const s = props.skill;
  const mine = s.mine!;
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const [text, setText] = useState<string | null>(null);
  useEffect(() => setText(null), [mine.skill]);
  const tools = (useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook }).data?.tools ?? []).filter((t) => t.who.includes("对话") && t.name !== "pomelo_skill" && t.name !== "pomelo_ask_user");
  const groups = [...new Set(tools.map((t) => t.group))];
  const save = (skill: string, picked: string[]) =>
    void youziApi.mySkillSave(mine.id, skill, picked).then(
      () => (void qc.invalidateQueries({ queryKey: SKILLS_KEY }), setText(null)),
      (e) => toast(errorText(e), "error"),
    );
  const remove = async () => {
    if (!(await confirm({ title: `删除技能「${s.name}」？`, confirmLabel: "删除", danger: true }))) return;
    try {
      await youziApi.mySkillDelete(mine.id);
      await qc.invalidateQueries({ queryKey: SKILLS_KEY });
      props.onDeleted();
    } catch (e) {
      toast(errorText(e), "error");
    }
  };
  const toggle = (name: string) => save(text ?? mine.skill, mine.tools.includes(name) ? mine.tools.filter((t) => t !== name) : [...mine.tools, name]);
  return (
    <div className="flex flex-col gap-4 text-sm">
      <div className="flex items-center gap-2">
        <p className="text-base font-bold">{s.name}</p>
        <span className="rounded-control bg-muted px-1.5 text-xs text-muted-foreground">{s.command}</span>
        <span className="flex-1" />
        <IconButton label={`删除技能「${s.name}」`} tip="删除" danger onClick={() => void remove()}>
          <Trash2 size={14} />
        </IconButton>
      </div>
      <MdField
        label="SKILL.md"
        rows={12}
        value={text ?? mine.skill}
        onChange={setText}
        onBlur={() => {
          if (text == null || text === mine.skill) return setText(null);
          save(text, mine.tools);
        }}
        className="max-w-2xl font-mono text-xs"
      />
      <div className="flex max-w-2xl flex-col gap-2">
        <span className="text-xs text-muted-foreground">工具</span>
        {groups.map((g) => (
          <div key={g} className="flex flex-wrap items-center gap-1.5">
            <span className="w-20 shrink-0 text-xs text-muted-foreground">{g}</span>
            {tools
              .filter((t) => t.group === g)
              .map((t) => {
                const on = mine.tools.includes(t.name);
                return (
                  <button
                    key={t.name}
                    type="button"
                    aria-pressed={on}
                    onClick={() => toggle(t.name)}
                    className={`pm-chip outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "pm-cat-mint" : "text-muted-foreground"}`}
                    style={on ? ({ boxShadow: "inset 0 0 0 1.6px var(--color-pen)" } as CSSProperties) : undefined}
                  >
                    {t.label}
                  </button>
                );
              })}
          </div>
        ))}
      </div>
      <div className="max-w-lg">
        <Switches skill={s} />
      </div>
      {confirmDialog}
    </div>
  );
}

type Check = Extract<SkillFlowNode, { kind: "check" }>;
/** merge: the check's 是 side goes on at a later step, the other side (`rest`: the steps until then) too,
 * and both meet there; else its 是 side ends (or goes back) and the line goes straight on. */
type Tree = Exclude<SkillFlowNode, Check> | { kind: "fork"; check: Check; merge: boolean; rest: Tree[] };

/** The flow as a tree; `exit`: the step this run flows into (where an outer fork meets). */
function grow(nodes: SkillFlowNode[], exit: string | null): Tree[] {
  const out: Tree[] = [];
  for (let i = 0; i < nodes.length; i++) {
    const n = nodes[i];
    if (n.kind !== "check") {
      out.push(n);
      continue;
    }
    const rest = nodes.slice(i + 1);
    const at = n.join ? rest.findIndex((m) => m.kind === "step" && m.text === n.join) : -1;
    if (at >= 0) {
      out.push({ kind: "fork", check: n, merge: true, rest: grow(rest.slice(0, at), n.join) });
      i += at;
    } else if (n.join && n.join === exit) {
      out.push({ kind: "fork", check: n, merge: true, rest: grow(rest, exit) });
      break;
    } else out.push({ kind: "fork", check: n, merge: false, rest: [] });
  }
  return out;
}

/** A line down (`grow`: as long as its branch). */
const Down = (props: { grow?: boolean; short?: boolean }) => <span aria-hidden className={`block w-px shrink-0 bg-muted-foreground/60 ${props.grow ? "min-h-3 flex-1" : props.short ? "h-2" : "h-3.5"}`} />;
/** A branch's half of the bar it hangs from (top) or meets the other on (bottom): the half toward the middle. */
const Half = (props: { side: "left" | "right"; at: "top" | "bottom" }) => <span aria-hidden className={`absolute h-px bg-muted-foreground/60 ${props.at === "top" ? "top-0" : "bottom-0"} ${props.side === "left" ? "right-0 left-1/2" : "right-1/2 left-0"}`} />;

function Box(props: { tone?: "first" | "last" | "check"; narrow?: boolean; children: ReactNode }) {
  const fill = props.tone === "first" ? "var(--accent)" : props.tone === "check" ? "var(--muted)" : "var(--card)";
  const text = typeof props.children === "string" ? props.children : "";
  return (
    <span
      data-hand="frame"
      data-r={props.tone === "check" ? "18" : "10"}
      data-sw={props.tone === "last" ? "1.8" : "1.3"}
      data-amp="0.5"
      data-fill={fill}
      data-stroke={props.tone === "last" ? "var(--primary)" : undefined}
      data-seed={seedOf(text)}
      className={`relative block px-3 py-1.5 text-center ${props.narrow ? "max-w-[9rem] text-xs" : "max-w-[15rem] text-sm"} ${props.tone === "first" ? "text-accent-foreground" : ""}`}
    >
      {props.children}
    </span>
  );
}

/** A steady seed per box, so its hand-drawn edge doesn't change between renders. */
const seedOf = (text: string) => 1700 + ([...text].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 997, 7) % 300);

/** One side of a fork: hangs from the bar, its label, its steps; `on`: goes on down to where both meet. */
function Branch(props: { side: "left" | "right"; label: string; on: boolean; children?: ReactNode }) {
  return (
    <div className="relative flex flex-col items-center px-2.5">
      <Half side={props.side} at="top" />
      <Down short />
      <span className="py-0.5 text-xs text-muted-foreground">{props.label}</span>
      <Down short />
      {props.children}
      {props.on && (
        <>
          <Down grow />
          <Half side={props.side} at="bottom" />
        </>
      )}
    </div>
  );
}

function Run(props: { items: Tree[]; ends: string[]; narrow?: boolean }) {
  return (
    <div className="flex flex-col items-center">
      {props.items.map((t, i) => (
        <Fragment key={i}>
          {i > 0 && <Down />}
          <Node t={t} ends={props.ends} narrow={props.narrow} />
        </Fragment>
      ))}
    </div>
  );
}

function Node(props: { t: Tree; ends: string[]; narrow?: boolean }) {
  const t = props.t;
  if (t.kind === "step") return <Box narrow={props.narrow} tone={t.text === props.ends[0] ? "first" : t.text === props.ends[1] ? "last" : undefined}>{t.text}</Box>;
  if (t.kind === "again")
    return (
      <span data-hand="frame" data-r="10" data-sw="1.1" data-amp="0.5" data-stroke="var(--muted-foreground)" data-seed={seedOf(t.text)} className={`relative flex items-center gap-1.5 px-3 py-1 text-xs text-muted-foreground ${props.narrow ? "max-w-[9rem]" : "max-w-[15rem]"}`}>
        <RefreshCw size={12} className="shrink-0" />
        <span className="min-w-0">{t.text}<span className="block opacity-80">回到「{t.back}」</span></span>
      </span>
    );
  const c = t.check;
  const side = (
    <div className="flex flex-col items-center">
      {c.side.map((s, j) => (
        <Fragment key={j}>
          {j > 0 && <Down />}
          <Box narrow>{s}</Box>
        </Fragment>
      ))}
      {!t.merge && c.join && (
        <>
          <Down short />
          <span className="flex max-w-[9rem] items-center gap-1 text-center text-xs text-muted-foreground">
            <RefreshCw size={12} className="shrink-0" />
            回到「{c.join}」
          </span>
        </>
      )}
    </div>
  );
  return (
    <div className="flex flex-col items-center">
      <Box tone="check" narrow={props.narrow}>{c.ask}</Box>
      <Down />
      {t.merge ? (
        <div className="flex">
          <Branch side="left" label={c.yes} on>{side}</Branch>
          <Branch side="right" label={c.no} on>{t.rest.length > 0 && <Run items={t.rest} ends={props.ends} narrow />}</Branch>
        </div>
      ) : (
        // the line goes straight on: the 是 side to the left, as much room kept on the right
        <div className="grid grid-cols-[1fr_auto_1fr]">
          <Branch side="left" label={c.yes} on={false}>{side}</Branch>
          <div className="relative flex flex-col items-center">
            <Half side="right" at="top" />
            <Down short />
            <span className="px-1 py-0.5 text-xs text-muted-foreground">{c.no}</span>
            <Down grow />
          </div>
          <span />
        </div>
      )}
    </div>
  );
}

/** A flow (a skill's; 年度总结's in 定时) as a tree, in the middle: boxes top to bottom (the input tinted, the result with a 柚红
 * edge, a check filled) joined by solid lines; a check splits into two labelled lines, which meet again
 * where its 是 side goes on, or its 是 side branches off and ends (or says where it goes back to) while
 * the line goes straight on. A loop is a box saying where it goes back to. Wider than the pane: scrolls. */
export function FlowChart(props: { flow: SkillFlowNode[] }) {
  const steps = props.flow.flatMap((n) => (n.kind === "step" ? [n.text] : []));
  return (
    <div aria-label="流程" className="-m-1 overflow-x-auto p-1">
      <div className="mx-auto flex w-max min-w-full justify-center py-1">
        <Run items={grow(props.flow, null)} ends={[steps[0], steps[steps.length - 1]]} />
      </div>
    </div>
  );
}

/** The contact general-book-lookup / general-film-lookup send to Wikidata and Open Library (one for both). */
function ContactField(props: { value: string | null }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [value, setValue] = useState(props.value ?? "");
  useEffect(() => setValue(props.value ?? ""), [props.value]);
  const save = async (e: FormEvent) => {
    e.preventDefault();
    try {
      qc.setQueryData(SKILLS_KEY, await youziApi.skillContactSet(value));
      toast(value.trim() ? "已保存" : "已清掉");
    } catch (err) {
      toast(errorText(err), "error");
    }
  };
  return (
    <div className="flex flex-col gap-1.5 border-t pt-4">
      <p>联系邮箱</p>
      <form onSubmit={save} className="flex items-center gap-2">
        <TextInput type="email" autoComplete="off" aria-label="联系邮箱" value={value} onChange={(e) => setValue(e.target.value)} className="min-w-0 flex-1" />
        <Button type="submit" variant="primary" disabled={value.trim() === (props.value ?? "")}>
          保存
        </Button>
      </form>
    </div>
  );
}

function KeyField(props: { spec: SkillKey }) {
  const k = props.spec;
  const qc = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const save = async (e: FormEvent) => {
    e.preventDefault();
    try {
      qc.setQueryData(SKILLS_KEY, await youziApi.skillKeySave(k.account, value));
      setValue("");
      setEditing(false);
      toast("已保存");
    } catch (err) {
      toast(errorText(err), "error");
    }
  };
  const remove = () =>
    void youziApi.skillKeyRemove(k.account).then(
      (list) => qc.setQueryData(SKILLS_KEY, list),
      (e) => toast(errorText(e), "error"),
    );
  return (
    <div className="flex flex-col gap-1.5 border-t pt-4">
      <p>
        {k.label}
        {!k.required && <span className="text-muted-foreground">（选填）</span>}
      </p>
      {editing || !k.saved ? (
        <form onSubmit={save} className="flex items-center gap-2">
          <TextInput type="password" autoComplete="off" aria-label={k.label} value={value} onChange={(e) => setValue(e.target.value)} className="min-w-0 flex-1 font-mono" />
          <Button type="submit" variant="primary" disabled={!value.trim()}>
            保存
          </Button>
          {editing && <Button onClick={() => (setEditing(false), setValue(""))}>取消</Button>}
        </form>
      ) : (
        <div className="flex items-center gap-2">
          <span className="flex-1 text-muted-foreground">已保存</span>
          <Button onClick={() => setEditing(true)}>更新</Button>
          <Button variant="ghost-danger" onClick={remove}>
            移除
          </Button>
        </div>
      )}
    </div>
  );
}

// ---------- asking for skills (the input of the 柚子 page and the 小窗) ----------

/** The skills each draft asks for (「/名称」, 联网): only for its next question. */
export function useAskedSkills(draftKey: string) {
  const skills = useSkills().data ?? [];
  const toast = useToast();
  const [asked, setAsked] = useState<Record<string, string[]>>({});
  const now = asked[draftKey] ?? [];
  const usable = skills.filter((s) => s.enabled && s.ready);
  const toggle = (key: string) => {
    const s = skills.find((x) => x.key === key);
    if (!s?.enabled) return;
    if (!s.ready) return toast(`${s.name}缺 ${s.keys.filter((k) => k.required).map((k) => k.label).join("、")}`, "error");
    setAsked((m) => ({ ...m, [draftKey]: now.includes(key) ? now.filter((k) => k !== key) : [...now, key] }));
  };
  const clear = (key: string) => setAsked(({ [key]: _, ...rest }) => rest);
  return { skills, asked: now, usable: usable.map((s) => ({ key: s.key, name: s.name })), toggle, clear };
}

/** Above the input: the skills the next question asks for. */
export function SkillChips(props: { skills: Skill[]; asked: string[]; onRemove: (key: string) => void }) {
  return (
    <>
      {props.asked.map((k) => {
        const s = props.skills.find((x) => x.key === k);
        return (
          <span key={k} className="inline-flex h-6 items-center gap-1 rounded-full bg-accent pr-1 pl-2.5 text-xs text-accent-foreground">
            {s?.command ?? k}
            <button type="button" aria-label={`不用${s?.name ?? k}`} onClick={() => props.onRemove(k)} className="rounded-full p-0.5 outline-none hover:bg-black/5 focus-visible:ring-2 focus-visible:ring-ring">
              <X size={11} />
            </button>
          </span>
        );
      })}
    </>
  );
}
