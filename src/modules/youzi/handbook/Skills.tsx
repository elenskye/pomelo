// 手册 → 技能: what 柚子 can do (rules in Rust skills/, tools/mod.rs `Group`), 内置 and 插件 (the engine's, outside services,
// mine). Left the list, right the chosen one: its one switch (on: used when a question needs it), its keys (keychain only:
// shown as 已保存, never read back), its tools (Tools.tsx), and for each SKILL.md it has the flow (FlowChart.tsx) and the
// text (the 手册 prompt `skill.<key>`, mine to change). One of mine: its SKILL.md and the tools it ticks.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Plus } from "@/shared/icons";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, IconButton, Picked, Switch, TextInput } from "@/shared/ui";
import { SKILLS_KEY, youziApi, useHandbook, useSkills, type Skill, type SkillKey } from "../api";
import { FlowChart } from "../FlowChart";
import { Pick } from "../SideSetup";
import { inYouziBook } from "./nav";
import { PromptBody } from "./PromptEdit";
import { ToolDialog, ToolRow } from "./Tools";

/** A new skill's SKILL.md: the front matter only (Rust mine.rs wants both fields filled). */
const NEW_SKILL = "---\nname: my-skill\ndescription: 新技能\n---\n";

/** 手册 → 技能: the list on the left (内置, 插件), the chosen one on the right. */
export function SkillsChapter() {
  const qc = useQueryClient();
  const toast = useToast();
  const skills = useSkills().data ?? [];
  const [chosen, setChosen] = useState<string | null>(null);
  const shown = skills.find((s) => s.key === chosen) ?? skills[0];
  const free = () => {
    for (let n = 1; ; n++) if (!skills.some((s) => s.name === `my-skill-${n}`)) return `my-skill-${n}`;
  };
  const create = () =>
    void youziApi.mySkillSave(null, NEW_SKILL.replace("my-skill", free()), []).then(
      (key) => (void qc.invalidateQueries({ queryKey: SKILLS_KEY }), setChosen(key)),
      (e) => toast(errorText(e), "error"),
    );
  const row = (s: Skill, i: number) => {
    const on = s.key === shown?.key;
    return (
      <button
        key={s.key}
        type="button"
        onClick={() => setChosen(s.key)}
        aria-current={on}
        className={`side-row w-full gap-2 px-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "on" : ""} ${s.enabled ? "" : "text-muted-foreground"}`}
      >
        {on && <Picked seed={1500 + (i % 9)} />}
        <span className="min-w-0 flex-1 truncate">{s.name}</span>
        {s.enabled && !s.ready && <span className="size-1.5 shrink-0 rounded-full bg-primary" aria-label="还缺 Key" />}
      </button>
    );
  };
  return (
    <div className="flex min-h-0 flex-1 rounded-card border bg-card">
      <nav aria-label="技能" className="side-list flex w-56 shrink-0 flex-col p-3">
        <div className="-m-1 min-h-0 flex-1 space-y-0.5 overflow-x-hidden overflow-y-auto p-1">
          <p className="px-3 pb-0.5 text-xs text-muted-foreground">内置</p>
          {skills.filter((s) => !s.plugin).map(row)}
          <div className="flex items-center justify-between pt-3 pb-0.5 pl-3">
            <span className="text-xs text-muted-foreground">插件</span>
            <IconButton label="新增" onClick={create}>
              <Plus size={14} />
            </IconButton>
          </div>
          {skills.filter((s) => s.plugin).map(row)}
        </div>
      </nav>
      <div className="flex min-w-0 flex-1 flex-col px-6 py-5">
        <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">{shown && (shown.mine ? <MySkillPane key={shown.key} skill={shown} onDeleted={() => setChosen(null)} /> : <SkillPane key={shown.key} skill={shown} />)}</div>
      </div>
    </div>
  );
}

/** Its name and switch. */
function Head(props: { skill: Skill }) {
  const s = props.skill;
  const qc = useQueryClient();
  const toast = useToast();
  const set = (enabled: boolean) =>
    void youziApi.skillSet(s.key, enabled).then(
      (list) => qc.setQueryData(SKILLS_KEY, list),
      (e) => toast(errorText(e), "error"),
    );
  return (
    <div className="flex items-center gap-3">
      <p className="text-base font-bold">{s.name}</p>
      {s.problem && <span className="text-xs text-destructive">{s.problem}</span>}
      <span className="flex-1" />
      <Switch label="启用" checked={s.enabled} onChange={set} />
    </div>
  );
}

const LOAD_ORDER: Record<string, number> = { 常驻: 0, 预带: 1, 按需: 2 };

function SkillPane(props: { skill: Skill }) {
  const s = props.skill;
  const book = useHandbook().data;
  const [open, setOpen] = useState<string | null>(null);
  const tools = (book?.tools ?? [])
    .filter((t) => t.group === s.name && inYouziBook.tool(t.who))
    .sort((a, b) => (LOAD_ORDER[a.loading ?? ""] ?? 3) - (LOAD_ORDER[b.loading ?? ""] ?? 3));
  const shown = tools.find((t) => t.name === open);
  return (
    <div className="flex max-w-3xl flex-col gap-4 text-sm">
      <Head skill={s} />
      {s.usesContact && <ContactField value={s.contact} />}
      {s.keys.map((k) => (
        <KeyField key={k.account} spec={k} />
      ))}
      {tools.length > 0 && (
        <div className="border-t pt-2">
          {tools.map((t) => (
            <ToolRow key={t.name} tool={t} onOpen={() => setOpen(t.name)} />
          ))}
        </div>
      )}
      {s.parts.map((p) => {
        const md = book?.prompts.find((x) => x.key === `skill.${p.key}`);
        return (
          <div key={p.key} className="flex flex-col gap-4 border-t pt-4">
            {s.parts.length > 1 && <p className="font-bold">{p.name}</p>}
            <FlowChart flow={p.flow} />
            {md && (
              <div className="flex max-w-2xl flex-col gap-1.5">
                <span className="text-xs text-muted-foreground">SKILL.md</span>
                <PromptBody prompt={md} />
              </div>
            )}
          </div>
        );
      })}
      {shown && <ToolDialog tool={shown} onClose={() => setOpen(null)} />}
    </div>
  );
}

/** One of mine: SKILL.md (saved when it loses focus), the tools it ticks, its switch, delete. */
function MySkillPane(props: { skill: Skill; onDeleted: () => void }) {
  const s = props.skill;
  const mine = s.mine!;
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const [text, setText] = useState<string | null>(null);
  useEffect(() => setText((t) => (t === mine.skill ? null : t)), [mine.skill]);
  const tools = (useHandbook().data?.tools ?? []).filter((t) => t.who.includes("对话") && t.name !== "pomelo_skill" && t.name !== "pomelo_ask_user");
  const groups = [...new Set(tools.map((t) => t.group))];
  const sent = useRef<string | null>(null);
  const gone = useRef(false);
  const save = (skill: string, picked: string[]) => {
    sent.current = skill;
    void youziApi
      .mySkillSave(mine.id, skill, picked)
      .then(async () => {
        await qc.invalidateQueries({ queryKey: SKILLS_KEY });
        sent.current = null;
        setText((t) => (t === skill ? null : t)); // typed during the round trip: stays, saved on the next blur
      })
      .catch((e) => ((sent.current = null), toast(errorText(e), "error")));
  };
  // the field going away while focused fires no blur
  const live = useRef({ text, skill: mine.skill, tools: mine.tools, save });
  live.current = { text, skill: mine.skill, tools: mine.tools, save };
  useEffect(
    () => () => {
      const l = live.current;
      if (l.text != null && l.text !== l.skill && l.text !== sent.current && !gone.current) l.save(l.text, l.tools);
    },
    [],
  );
  const remove = async () => {
    if (!(await confirm({ title: `删除技能「${s.name}」？`, confirmLabel: "删除", danger: true }))) return;
    gone.current = true;
    try {
      await youziApi.mySkillDelete(mine.id);
      await qc.invalidateQueries({ queryKey: SKILLS_KEY });
      props.onDeleted();
    } catch (e) {
      gone.current = false;
      toast(errorText(e), "error");
    }
  };
  const toggle = (name: string) => save(text ?? mine.skill, mine.tools.includes(name) ? mine.tools.filter((t) => t !== name) : [...mine.tools, name]);
  return (
    <div className="flex max-w-3xl flex-col gap-4 text-sm">
      <Head skill={s} />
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
            <span className="w-28 shrink-0 text-xs text-muted-foreground">{g}</span>
            {tools
              .filter((t) => t.group === g)
              .map((t) => {
                const on = mine.tools.includes(t.name);
                return <Pick key={t.name} small on={on} label={t.label} onClick={() => toggle(t.name)} />;
              })}
          </div>
        ))}
      </div>
      <div className="flex">
        <Button variant="ghost-danger" onClick={() => void remove()}>
          删除
        </Button>
      </div>
      {confirmDialog}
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
