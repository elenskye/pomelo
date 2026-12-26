// What a 子对话 is set up with (Rust library.rs `Setup`): icon and name, prompt, the three switches (柚子的人格,
// 读记忆, 写记忆), the 技能 ticked (the 手册's list; faded: off there, or without its Key), the 知识库 chosen and its 预设. One form for an open 子对话's 配置, a template in
// the 手册 and a 开子对话 item on a card; each decides when to save (`onBlur` after typing, `onChange` for the rest).
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Dropdown } from "@/shared/Dropdown";
import { errorText } from "@/shared/feedback";
import { IconField } from "@/shared/iconLibrary";
import { Modal } from "@/shared/Modal";
import { MdField } from "@/shared/editor/MdField";
import { Switch, TextInput } from "@/shared/ui";
import { youziApi, useSideTemplates, useSkills, type SideItem, type SideSetup } from "./api";
import { ProfilePicker } from "./ModelMenu";

export type SideDraft = { name: string; prompt: string; icon: string | null; setup: SideSetup };

const SWITCHES: readonly { key: "persona" | "memoRead" | "memoWrite"; label: string }[] = [
  { key: "persona", label: "柚子的人格" },
  { key: "memoRead", label: "读记忆" },
  { key: "memoWrite", label: "写记忆" },
];

/** A small block pressed on or off (the selected color under it): tools, 知识库, 发给云端, a skill's tools. */
export function Pick(props: { on: boolean; label: React.ReactNode; onClick: () => void; small?: boolean; faded?: boolean }) {
  return (
    <button
      type="button"
      aria-pressed={props.on}
      onClick={props.onClick}
      className={`pm-press rounded-control px-2 py-1 ${props.small ? "text-xs" : "text-sm"} outline-none focus-visible:ring-2 focus-visible:ring-ring ${props.on ? "bg-accent text-accent-foreground" : "text-muted-foreground hover:bg-muted hover:text-foreground"} ${props.faded ? "opacity-45" : ""}`}
    >
      {props.label}
    </button>
  );
}

function Row(props: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">{props.label}</span>
      <div className="flex flex-wrap gap-1">{props.children}</div>
    </div>
  );
}

export function SideSetupForm(props: { value: SideDraft; onChange: (v: SideDraft) => void; onBlur?: () => void; promptRows?: number; extra?: React.ReactNode }) {
  const v = props.value;
  const s = v.setup;
  const libraries = (useQuery({ queryKey: ["youzi", "kb"], queryFn: youziApi.kbOverview, refetchOnMount: "always" }).data?.libraries ?? []).filter((l) => !l.inbox);
  const skills = (useSkills().data ?? []).filter((k) => k.side);
  const set = (setup: Partial<SideSetup>) => props.onChange({ ...v, setup: { ...s, ...setup } });
  const flip = (list: string[] | number[], x: string | number) => (list as (string | number)[]).includes(x) ? (list as (string | number)[]).filter((y) => y !== x) : [...list, x];
  return (
    <>
      <div className="flex items-center gap-2">
        <IconField icon={v.icon} label="图标" onChange={(icon) => props.onChange({ ...v, icon })} />
        <TextInput aria-label="名字" className="min-w-0 flex-1" value={v.name} maxLength={40} onChange={(e) => props.onChange({ ...v, name: e.target.value })} onBlur={props.onBlur} />
      </div>
      <MdField label="提示词" rows={props.promptRows ?? 6} value={v.prompt} onChange={(prompt) => props.onChange({ ...v, prompt })} onBlur={props.onBlur} />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
        {SWITCHES.map((w) => (
          <span key={w.key} className="flex items-center gap-2">
            <Switch label={w.label} checked={s[w.key]} onChange={(on) => set({ [w.key]: on })} />
            {w.label}
          </span>
        ))}
      </div>
      {([["内置", false], ["插件", true]] as const).map(([label, plugin]) => (
        <Row key={label} label={label}>
          {skills
            .filter((k) => k.plugin === plugin)
            .map((k) => (
              <Pick key={k.key} on={s.tools.includes(k.key)} faded={!k.enabled || !k.ready} label={k.name} onClick={() => set({ tools: flip(s.tools, k.key) as string[] })} />
            ))}
        </Row>
      ))}
      {libraries.length > 0 && (
        <Row label="知识库">
          {libraries.map((l) => (
            <Pick key={l.id} on={s.libraries.includes(l.id)} label={l.name} onClick={() => set({ libraries: flip(s.libraries, l.id) as number[] })} />
          ))}
        </Row>
      )}
      <Row label="预设">
        <ProfilePicker label="预设" value={s.profile} follow="柚子现在选的" onChange={(profile) => set({ profile })} block />
      </Row>
      {props.extra}
    </>
  );
}

/** A 开子对话 item on a card, changed before confirming (or started again from a template). */
export function SideItemDialog(props: { item: SideItem; onSave: (item: SideItem) => Promise<unknown>; onClose: () => void }) {
  const [draft, setDraft] = useState<SideDraft>(props.item);
  const [error, setError] = useState<string | null>(null);
  const templates = useSideTemplates().data ?? [];
  return (
    <Modal
      title="开子对话"
      size="xl"
      error={error}
      submitLabel="保存"
      submitDisabled={!draft.name.trim()}
      onClose={props.onClose}
      onSubmit={(e) => {
        e.preventDefault();
        props.onSave(draft).then(props.onClose, (err) => setError(errorText(err)));
      }}
      footerLeft={
        templates.length > 0 && (
          <Dropdown<number | null>
            plain
            ariaLabel="从模板开"
            value={null}
            options={templates.map((t) => ({ value: t.id as number | null, label: t.name }))}
            onChange={(id) => {
              const t = templates.find((x) => x.id === id);
              if (t) setDraft({ name: t.name, prompt: t.prompt, icon: t.icon, setup: t.setup });
            }}
            renderTrigger={() => <span className="text-sm text-muted-foreground">模板</span>}
          />
        )
      }
    >
      <div className="flex flex-col gap-2.5">
        <SideSetupForm value={draft} onChange={setDraft} promptRows={8} />
      </div>
    </Modal>
  );
}
