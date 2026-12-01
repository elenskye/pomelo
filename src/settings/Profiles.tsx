// 设置 → 模型预设 (rules in Rust cloud.rs, profiles.rs, bill.rs): 模型 (the models typed in: interface, API model name,
// limits, what it can do about thinking, price; drag to reorder, edit, delete, add; the local ones come from the catalog),
// 预设 (each a model with 思考, 思考强度, 最大输入 / 输出 and a note: the only thing the rest of Pomelo picks), and
// 月度账单 (this month's spending by profile and model, the limit, the rate, the months before).
import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { GripVertical, Pencil, Plus, Trash2 } from "@/shared/icons";
import { Dropdown, type DropdownOption } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Modal } from "@/shared/Modal";
import { useSortable } from "@/shared/sortable";
import { Button, Field, IconButton, ProgressBar, Segmented, Switch, TextArea, TextInput } from "@/shared/ui";
import { BILL_KEY, SERVICE_NAMES, YUAN, cloudOf, usd, useBill, youziApi, useRefreshStatus, useYouziStatus, type Bill, type BillLine, type CloudModel, type Profile, type Service, type Think, type YouziStatus } from "@/modules/youzi/api";
import { THINK_LABELS } from "@/modules/youzi/Thinking";
import { Row, Section } from "./layout";

/** 1048576 → 1M, 524288 → 512K, 128000 → 128K. */
export function tokens(n: number): string {
  if (n % 1_048_576 === 0) return `${n / 1_048_576}M`;
  if (n >= 1_000_000) return `${+(n / 1_000_000).toFixed(2)}M`;
  if (n % 1024 === 0 && n % 1000 !== 0) return `${n / 1024}K`;
  if (n % 1000 === 0) return `${n / 1000}K`;
  return n.toLocaleString("zh-CN");
}
const sign = (s: Service) => (YUAN.includes(s) ? "¥" : "$");
const money = (v: number) => String(+v.toFixed(4));

// ---------- 模型 ----------

const EMPTY_MODEL: CloudModel = { id: "", name: "", apiModel: "", service: "deepSeek", contextWindow: 1_048_576, maxOutputTokens: 32_768, thinking: "switch", efforts: [], defaultEffort: null, price: null };

function ModelDialog(props: { model: CloudModel; onClose: () => void }) {
  const [m, setM] = useState(props.model);
  const [levels, setLevels] = useState(props.model.efforts.join(", "));
  const [price, setPrice] = useState(() => (["input", "output", "cacheRead"] as const).map((k) => (props.model.price ? String(props.model.price[k]) : "")));
  const [error, setError] = useState<string | null>(null);
  const refresh = useRefreshStatus();
  const num = (v: string) => Number(v.replace(/[^\d]/g, "")) || 0;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const priced = price.some((p) => p.trim() !== "");
    const n = price.map((p) => Number(p.trim() || "0"));
    if (priced && n.some((v) => !Number.isFinite(v) || v < 0)) return setError("定价写每百万 token 的价格（0 到 10000）。");
    try {
      await youziApi.cloudModelSave({ ...m, efforts: m.thinking === "never" ? [] : levels.split(/[\s,，、/]+/).filter(Boolean), defaultEffort: null, price: priced ? { input: n[0], output: n[1], cacheRead: n[2] } : null });
      void refresh();
      props.onClose();
    } catch (err) {
      setError(errorText(err));
    }
  };
  const unit = `${sign(m.service)} / 百万 token`;
  return (
    <Modal title={props.model.id ? "编辑模型" : "新增模型"} onClose={props.onClose} onSubmit={submit} error={error} submitLabel="保存">
      <div className="grid grid-cols-2 gap-3">
        <Field label="名称">
          <TextInput autoFocus value={m.name} onChange={(e) => setM({ ...m, name: e.target.value })} />
        </Field>
        <Field label="接口">
          <Dropdown<Service> block ariaLabel="接口" value={m.service} options={(Object.keys(SERVICE_NAMES) as Service[]).map((s) => ({ value: s, label: SERVICE_NAMES[s] }))} onChange={(service) => setM({ ...m, service })} />
        </Field>
      </div>
      <Field label="模型名（发给接口的）">
        <TextInput className="font-mono" value={m.apiModel} onChange={(e) => setM({ ...m, apiModel: e.target.value })} />
      </Field>
      <div className="grid grid-cols-2 gap-3">
        <Field label="最大输入（token）">
          <TextInput inputMode="numeric" value={String(m.contextWindow)} onChange={(e) => setM({ ...m, contextWindow: num(e.target.value) })} />
        </Field>
        <Field label="最大输出（token）">
          <TextInput inputMode="numeric" value={String(m.maxOutputTokens)} onChange={(e) => setM({ ...m, maxOutputTokens: num(e.target.value) })} />
        </Field>
      </div>
      <Field label="思考">
        <div>
          <Segmented<Think> ariaLabel="思考" value={m.thinking} options={(["never", "switch", "always"] as Think[]).map((t) => ({ value: t, label: THINK_LABELS[t] }))} onChange={(thinking) => setM({ ...m, thinking })} />
        </div>
      </Field>
      {m.thinking !== "never" && (
        <Field label="思考强度（接口用的词，空着就是没有）">
          <TextInput aria-label="思考强度" className="font-mono" placeholder="low, high, max" value={levels} onChange={(e) => setLevels(e.target.value)} />
        </Field>
      )}
      <Field label={`定价（${unit}；空着就不计价）`}>
        <div className="grid grid-cols-3 gap-3">
          {(["输入", "输出", "缓存读"] as const).map((label, i) => (
            <label key={label} className="flex items-center gap-2 text-sm text-muted-foreground">
              <span className="shrink-0">{label}</span>
              <TextInput aria-label={`${label}价格`} inputMode="decimal" value={price[i]} onChange={(e) => setPrice(price.map((p, j) => (j === i ? e.target.value : p)))} />
            </label>
          ))}
        </div>
      </Field>
    </Modal>
  );
}

function modelLine(m: CloudModel): string {
  const think = m.thinking === "never" ? "不能思考" : `${THINK_LABELS[m.thinking]}${m.efforts.length ? `（${m.efforts.join(" / ")}）` : ""}`;
  const price = m.price ? `${sign(m.service)}${money(m.price.input)} / ${sign(m.service)}${money(m.price.output)} · 缓存读 ${sign(m.service)}${money(m.price.cacheRead)}` : "不计价";
  return `${SERVICE_NAMES[m.service]} · 输入 ${tokens(m.contextWindow)} · 输出 ${tokens(m.maxOutputTokens)} · ${think} · ${price}`;
}

function ModelsSection(props: { status: YouziStatus }) {
  const [editing, setEditing] = useState<CloudModel | null>(null);
  const [confirm, confirmDialog] = useConfirm();
  const toast = useToast();
  const refresh = useRefreshStatus();
  const list = props.status.cloud;
  const sort = useSortable((order) => void youziApi.cloudModelsReorder(order.map((i) => list[i].id)).then(refresh, (e) => toast(errorText(e), "error")));
  const remove = async (m: CloudModel) => {
    if (!(await confirm({ title: `删除模型「${m.name}」？`, confirmLabel: "删除", danger: true }))) return;
    youziApi.cloudModelDelete(m.id).then(refresh, (e) => toast(errorText(e), "error"));
  };
  const local = props.status.local.models;
  return (
    <Section
      title="模型"
      help="价格是每百万 token 的，DeepSeek、阿里云按人民币（中国站的价），其余按美元。DeepSeek 工作日 9–12、14–18 点（北京时间）按两倍算，Anthropic 写缓存按输入价的 1.25 倍算。"
      actions={
        <Button onClick={() => setEditing(EMPTY_MODEL)}>
          <Plus size={14} /> 新增模型
        </Button>
      }
    >
      <div ref={sort.listRef}>
        {list.length === 0 && <p className="px-4 py-3 text-sm text-muted-foreground">还没有</p>}
        {list.map((m, i) => (
          <div key={m.id} {...sort.item(i)} className="border-b bg-card last:border-b-0">
            <div {...sort.handle(i)} className="group flex min-h-12 items-center gap-3 px-4 py-2 text-sm">
              <GripVertical size={14} className="shrink-0 cursor-grab text-muted-foreground/60" />
              <div className="min-w-0 flex-1">
                <p className="truncate">
                  {m.name} <span className="font-mono text-xs text-muted-foreground">{m.apiModel}</span>
                </p>
                <p className="truncate text-xs text-muted-foreground">{modelLine(m)}</p>
              </div>
              <span className="pm-tip-host flex opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100">
                <IconButton label={`编辑「${m.name}」`} tip="编辑" onClick={() => setEditing(m)}>
                  <Pencil size={14} />
                </IconButton>
                <IconButton label={`删除「${m.name}」`} tip="删除" danger onClick={() => void remove(m)}>
                  <Trash2 size={14} />
                </IconButton>
              </span>
            </div>
          </div>
        ))}
      </div>
      <Row label="本地模型" help="~/Documents/LLM 的模型清单里的聊天模型，不用填，建预设时能选；不计价。">
        <span className="block truncate text-muted-foreground">{local.length ? local.map((m) => m.name).join("、") : "模型清单里没有"}</span>
      </Row>
      {editing && <ModelDialog model={editing} onClose={() => setEditing(null)} />}
      {confirmDialog}
    </Section>
  );
}

// ---------- 预设 ----------

type Fits = { think: Think; efforts: string[]; window: number; maxOutput: number; name: string };

function fitsOf(s: YouziStatus, model: string): Fits | null {
  if (model.startsWith("cloud:")) {
    const m = s.cloud.find((x) => `cloud:${x.id}` === model);
    return m ? { think: m.thinking, efforts: m.efforts, window: m.contextWindow, maxOutput: m.maxOutputTokens, name: m.name } : null;
  }
  const m = s.local.models.find((x) => `local:${x.key}` === model);
  return m ? { think: m.thinking ? "switch" : "never", efforts: [], window: m.context, maxOutput: Math.floor(m.context / 2), name: m.name } : null;
}

function modelOptions(s: YouziStatus): DropdownOption<string>[] {
  return [
    ...s.cloud.map((m) => ({ value: `cloud:${m.id}`, label: m.name, group: SERVICE_NAMES[m.service] })),
    ...s.local.models.map((m) => ({ value: `local:${m.key}`, label: m.name, group: "本地" })),
  ];
}

const EMPTY_PROFILE: Profile = { id: "", name: "", model: "", thinking: true, effort: null, maxInput: null, maxOutput: null, note: "" };

function ProfileDialog(props: { status: YouziStatus; profile: Profile; onClose: () => void }) {
  const [p, setP] = useState(props.profile);
  const [limits, setLimits] = useState([props.profile.maxInput, props.profile.maxOutput].map((n) => (n == null ? "" : String(n))));
  const [error, setError] = useState<string | null>(null);
  const refresh = useRefreshStatus();
  const fits = p.model ? fitsOf(props.status, p.model) : null;
  const thinks = fits ? (fits.think === "switch" ? p.thinking : fits.think === "always") : p.thinking;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const n = limits.map((v) => (v.trim() ? Number(v.replace(/[^\d]/g, "")) || 0 : null));
    try {
      await youziApi.profileSave({ ...p, thinking: thinks, effort: thinks ? p.effort : null, maxInput: n[0], maxOutput: n[1] });
      void refresh();
      props.onClose();
    } catch (err) {
      setError(errorText(err));
    }
  };
  const options = modelOptions(props.status);
  if (p.model && !options.some((o) => o.value === p.model)) options.push({ value: p.model, label: "（已经删除了）", group: "" });
  return (
    <Modal title={props.profile.id ? "编辑预设" : "新增预设"} onClose={props.onClose} onSubmit={submit} error={error} submitLabel="保存" submitDisabled={!p.model}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="预设名">
          <TextInput autoFocus value={p.name} maxLength={40} onChange={(e) => setP({ ...p, name: e.target.value })} />
        </Field>
        <Field label="模型">
          <Dropdown<string> block ariaLabel="模型" value={p.model} placeholder="选择模型" options={options} onChange={(model) => setP({ ...p, model, effort: fitsOf(props.status, model)?.efforts.includes(p.effort ?? "") ? p.effort : null })} />
        </Field>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Field label="思考">
          <div className="flex h-9 items-center gap-2 text-sm">
            <Switch label="思考" checked={thinks} disabled={!fits || fits.think !== "switch"} onChange={(thinking) => setP({ ...p, thinking })} />
            {fits && fits.think !== "switch" && <span className="text-xs text-muted-foreground">这个模型{THINK_LABELS[fits.think]}</span>}
          </div>
        </Field>
        <Field label="思考强度">
          {thinks && fits && fits.efforts.length > 0 ? (
            <Dropdown<string> block ariaLabel="思考强度" value={p.effort ?? ""} options={[{ value: "", label: "接口默认" }, ...fits.efforts.map((e) => ({ value: e, label: e }))]} onChange={(e) => setP({ ...p, effort: e || null })} />
          ) : (
            <p className="flex h-9 items-center text-sm text-muted-foreground">{!fits ? "先选模型" : thinks ? "这个模型没有强度" : "不思考"}</p>
          )}
        </Field>
      </div>
      <div className="grid grid-cols-2 gap-3">
        {(["最大输入", "最大输出"] as const).map((label, i) => (
          <Field key={label} label={`${label}（token）`}>
            <TextInput aria-label={label} inputMode="numeric" placeholder={fits ? `空着：${tokens(i === 0 ? fits.window : fits.maxOutput)}` : "空着：模型的上限"} value={limits[i]} onChange={(e) => setLimits(limits.map((v, j) => (j === i ? e.target.value : v)))} />
          </Field>
        ))}
      </div>
      <Field label="预设说明">
        <TextArea aria-label="预设说明" rows={2} maxLength={500} value={p.note} onChange={(e) => setP({ ...p, note: e.target.value })} />
      </Field>
    </Modal>
  );
}

function profileLine(s: YouziStatus, p: Profile): string {
  const f = fitsOf(s, p.model);
  const think = !p.thinking ? "不思考" : p.effort ? `思考 · ${p.effort}` : "思考";
  const limits = [p.maxInput != null && `输入 ${tokens(p.maxInput)}`, p.maxOutput != null && `输出 ${tokens(p.maxOutput)}`].filter(Boolean);
  return [f?.name ?? "（模型已经删除了）", think, ...limits].join(" · ");
}

function ProfilesSection(props: { status: YouziStatus }) {
  const s = props.status;
  const [editing, setEditing] = useState<Profile | null>(null);
  const [confirm, confirmDialog] = useConfirm();
  const toast = useToast();
  const refresh = useRefreshStatus();
  const list = s.profiles;
  const sort = useSortable((order) => void youziApi.profilesReorder(order.map((i) => list[i].id)).then(refresh, (e) => toast(errorText(e), "error")));
  const remove = async (p: Profile) => {
    if (!(await confirm({ title: `删除预设「${p.name}」？`, message: "选了它的地方会改用柚子现在选的。", confirmLabel: "删除", danger: true }))) return;
    youziApi.profileDelete(p.id).then(refresh, (e) => toast(errorText(e), "error"));
  };
  const missing = (p: Profile) => {
    const m = cloudOf(s, p);
    return !!m && !s.keys.find((k) => k.service === m.service)?.saved;
  };
  return (
    <Section
      title="预设"
      help="柚子的对话、定时任务、今日简报、面板帮手和各个助手都只选预设：用哪个模型、思不思考、多用力、最多读多少写多少，都在预设里定。最大输入是对话压缩前能带的篇幅。"
      actions={
        <Button onClick={() => setEditing(EMPTY_PROFILE)}>
          <Plus size={14} /> 新增预设
        </Button>
      }
    >
      <div ref={sort.listRef}>
        {list.map((p, i) => (
          <div key={p.id} {...sort.item(i)} className="border-b bg-card last:border-b-0">
            <div {...sort.handle(i)} className="group flex min-h-12 items-center gap-3 px-4 py-2 text-sm">
              <GripVertical size={14} className="shrink-0 cursor-grab text-muted-foreground/60" />
              <div className="min-w-0 flex-1">
                <p className="flex items-center gap-2">
                  <span className="truncate">{p.name}</span>
                  {s.selection === `profile:${p.id}` && <span className="shrink-0 rounded-full bg-accent px-2 text-xs text-accent-foreground">柚子现在用</span>}
                  {missing(p) && <span className="shrink-0 text-xs text-destructive">缺 Key</span>}
                </p>
                <p className="truncate text-xs text-muted-foreground">{profileLine(s, p)}</p>
                {p.note && <p className="truncate text-xs text-muted-foreground">{p.note}</p>}
              </div>
              <span className="pm-tip-host flex opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100">
                <IconButton label={`编辑「${p.name}」`} tip="编辑" onClick={() => setEditing(p)}>
                  <Pencil size={14} />
                </IconButton>
                <IconButton label={`删除「${p.name}」`} tip="删除" danger disabled={list.length <= 1} onClick={() => void remove(p)}>
                  <Trash2 size={14} />
                </IconButton>
              </span>
            </div>
          </div>
        ))}
      </div>
      {editing && <ProfileDialog status={s} profile={editing} onClose={() => setEditing(null)} />}
      {confirmDialog}
    </Section>
  );
}

// ---------- 月度账单 ----------

function LimitRow(props: { bill: Bill }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [draft, setDraft] = useState<{ limit: string; fx: string } | null>(null);
  const b = props.bill;
  const shown = draft ?? { limit: b.limit == null ? "" : String(b.limit), fx: String(b.fx) };
  const save = () => {
    const limit = shown.limit.trim() ? Number(shown.limit) : null;
    void youziApi.billSet(limit, Number(shown.fx)).then(
      (v) => {
        setDraft(null);
        void qc.invalidateQueries({ queryKey: BILL_KEY });
        void qc.invalidateQueries({ queryKey: ["youzi", "status"] });
        qc.setQueryData([...BILL_KEY, null], v);
      },
      (e) => toast(errorText(e), "error"),
    );
  };
  return (
    <Row
      label="月度限额"
      help="到八成时首页的账单和柚子会提醒；到了限额，这个月不再发云端请求（本地模型照用），调高限额或到下个月恢复。人民币按这里的汇率折成美元。"
      actions={draft && <Button variant="primary" onClick={save}>保存</Button>}
    >
      <div className="flex flex-wrap items-center gap-x-6 gap-y-2 text-sm">
        <label className="flex items-center gap-2">
          <span className="text-muted-foreground">$</span>
          <TextInput aria-label="月度限额（美元）" inputMode="decimal" placeholder="不限" className="w-24" value={shown.limit} onChange={(e) => setDraft({ ...shown, limit: e.target.value })} />
        </label>
        <label className="flex items-center gap-2">
          <span className="text-muted-foreground">1 美元 =</span>
          <TextInput aria-label="汇率" inputMode="decimal" className="w-20" value={shown.fx} onChange={(e) => setDraft({ ...shown, fx: e.target.value })} />
          <span className="text-muted-foreground">人民币</span>
        </label>
      </div>
    </Row>
  );
}

function Lines(props: { lines: BillLine[]; total: number }) {
  if (!props.lines.length) return <span className="text-muted-foreground">这个月还没用过云端模型</span>;
  return (
    <ul className="space-y-1.5">
      {props.lines.map((l, i) => (
        <li key={`${l.name}-${l.service}`} className="flex items-center gap-3 text-sm">
          <span className="w-32 shrink-0 truncate">{l.name}</span>
          <span className="relative h-1.5 min-w-0 flex-1 overflow-clip rounded-full bg-muted">
            <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${props.total > 0 ? Math.max(2, (l.usd / props.total) * 100) : 0}%`, background: `var(--chart-${(i % 5) + 1})` }} />
          </span>
          <span className="w-40 shrink-0 text-right text-xs text-muted-foreground tabular-nums">
            {l.calls} 次 · {usd(l.usd)}
            {l.yuan != null && `（¥${l.yuan.toFixed(2)}）`}
            {l.unpriced > 0 && ` · ${l.unpriced} 次没计价`}
          </span>
        </li>
      ))}
    </ul>
  );
}

function BillSection() {
  const [month, setMonth] = useState<string | null>(null);
  const bill = useBill(month).data;
  const now = useBill().data;
  const [by, setBy] = useState<"profiles" | "models">("profiles");
  if (!bill || !now) return null;
  const months: DropdownOption<string | null>[] = [{ value: null, label: "本月" }, ...now.months.filter(([m]) => m !== now.month).map(([m]) => ({ value: m as string | null, label: `${m.replace("-", " 年 ")} 月` }))];
  const tone = bill.level === "over" ? "text-destructive" : bill.level === "near" ? "text-[var(--status-doing-fg)]" : "";
  return (
    <Section title="月度账单" help="按每次调用接口回报的用量和模型的定价算，记的是当时的价；停下、断开的按发出和收到的字估。本地模型不计。" actions={<Dropdown<string | null> ariaLabel="哪个月" align="end" value={month} options={months} onChange={setMonth} />}>
      <Row label={month ? `${month.replace("-", " 年 ")} 月` : "本月"}>
        <div className="space-y-1.5">
          <p className={`text-base tabular-nums ${tone}`}>
            {usd(bill.usd)}
            {bill.limit != null && <span className="text-sm text-muted-foreground"> / ${bill.limit}</span>}
            <span className="ml-2 text-xs text-muted-foreground">{bill.calls} 次调用</span>
          </p>
          {bill.limit != null && <ProgressBar done={Math.min(bill.usd, bill.limit)} total={bill.limit} />}
        </div>
      </Row>
      <Row label="花在哪" actions={<Segmented<"profiles" | "models"> ariaLabel="按什么分" value={by} options={[{ value: "profiles", label: "按预设" }, { value: "models", label: "按模型" }]} onChange={setBy} />}>
        <Lines lines={bill[by]} total={bill.usd} />
      </Row>
      {!month && <LimitRow bill={now} />}
    </Section>
  );
}

export function ProfilesPage() {
  const status = useYouziStatus().data;
  if (!status) return null;
  return (
    <>
      <ModelsSection status={status} />
      <ProfilesSection status={status} />
      <BillSection />
    </>
  );
}
