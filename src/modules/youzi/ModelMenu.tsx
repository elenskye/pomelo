// The model button (page header): 柚子现在选的, one of the 模型预设 (柚子 → 手册 → 预设); choosing a local one starts its model
// if needed. Shares its state with the menu bar (Rust keeps both). `ProfilePicker` is the same choice where it's a setting
// (定时, the helpers, each assistant, a 子对话's setup): nowhere else picks a model or how it thinks. A 子对话's header has
// `SideModelMenu`: its own preset.
import { ChevronDown, Cloud } from "@/shared/icons";
import { Dropdown, type DropdownAction, type DropdownOption } from "@/shared/Dropdown";
import { errorText, useToast } from "@/shared/feedback";
import { Button } from "@/shared/ui";
import { youziApi, selectedLabel, useRefreshStatus, useYouziStatus, type Dot, type Issue, type IssueAction, type YouziStatus } from "./api";

/** The profiles, in their order (`cloudOnly`: Importer, a backup). */
export function profileOptions(s: YouziStatus | undefined, cloudOnly = false): DropdownOption<string>[] {
  return (s?.profiles ?? []).filter((p) => !cloudOnly || p.model.startsWith("cloud:")).map((p) => ({ value: `profile:${p.id}`, label: p.name }));
}

/** A setting's 模型预设: `follow` names the empty choice (柚子现在选的, 跟默认…; none: one must be picked). A deleted one reads as
 * the follow choice (Rust falls back the same way), or as deleted where it doesn't (`markGone`: 跟默认 ≠ 柚子现在选的). */
export function ProfilePicker(props: { label: string; value: string | null; onChange: (v: string | null) => void; follow?: string; markGone?: boolean; cloudOnly?: boolean; block?: boolean; extra?: DropdownOption<string>[] }) {
  const status = useYouziStatus().data;
  const own = profileOptions(status, props.cloudOnly);
  const options: DropdownOption<string>[] = [...(props.follow ? [{ value: "", label: props.follow }] : []), ...own, ...(props.extra ?? [])];
  let value = props.value ?? "";
  const gone = !!value && !options.some((o) => o.value === value);
  if (gone && props.follow && !props.markGone && status) value = "";
  else if (gone) options.push({ value, label: "已删除" });
  return <Dropdown<string> block={props.block} ariaLabel={props.label} value={value} placeholder="选择预设" options={options} onChange={(v) => props.onChange(v || null)} />;
}

const DOT_COLOR: Record<Dot, string> = {
  ready: "var(--status-done-fg)",
  loading: "var(--status-doing-fg)",
  error: "var(--destructive)",
  off: "var(--muted-foreground)",
};

export function StatusDot(props: { dot: Dot | "cloud" }) {
  if (props.dot === "cloud") return <Cloud size={14} className="shrink-0 text-muted-foreground" />;
  const hollow = props.dot === "off";
  return (
    <span
      className={`inline-block size-2 shrink-0 rounded-full ${props.dot === "loading" ? "animate-pulse" : ""}`}
      style={hollow ? { boxShadow: `inset 0 0 0 1.5px ${DOT_COLOR.off}` } : { background: DOT_COLOR[props.dot] }}
    />
  );
}

/** The header menus' face: a status dot, the name, then (when it opens) an arrow. */
function MenuFace(props: { dot: Dot | "cloud"; name: string; missingKey?: boolean; open?: boolean }) {
  return (
    <>
      <span className="flex items-center gap-2">
        <StatusDot dot={props.dot} />
        <span className="max-w-56 truncate">{props.name}</span>
        {props.missingKey && <span className="text-xs text-destructive">缺 Key</span>}
      </span>
      {props.open !== undefined && <ChevronDown size={14} className={`text-muted-foreground transition-transform duration-150 ${props.open ? "rotate-180" : ""}`} />}
    </>
  );
}

export function ModelMenu(props: { status: YouziStatus }) {
  const s = props.status;
  const toast = useToast();
  const refresh = useRefreshStatus();
  const label = selectedLabel(s);
  // replies being written keep their profile: switching is fine, except the local model while it answers
  const localBusy = s.active.some((a) => a.model.startsWith("local:"));
  const actions: DropdownAction[] =
    s.local.active && !s.local.working && !localBusy
      ? [{ label: "停止本地模型", onSelect: () => void youziApi.stopModel().then(refresh, (e) => toast(errorText(e), "error")) }]
      : [];
  if (s.local.working)
    return (
      <span className="inline-flex items-center gap-1.5 rounded-control border bg-card py-1.5 pr-3 pl-3 text-sm text-muted-foreground">
        <MenuFace dot={label.dot} name={label.title} missingKey={label.missingKey} />
      </span>
    );
  return (
    <Dropdown
      ariaLabel="选择预设"
      align="end"
      value={s.selection}
      options={profileOptions(s)}
      actions={actions}
      onChange={(choice) => void youziApi.select(choice).then(refresh, (e) => toast(errorText(e), "error"))}
      renderTrigger={(_, open) => <MenuFace dot={label.dot} name={label.title} missingKey={label.missingKey} open={open} />}
    />
  );
}

/** A 子对话's header (2.0 P6): its own 模型预设 (empty = 柚子现在选的, shown as what that is now). */
export function SideModelMenu(props: { status: YouziStatus; profile: string | null; onChange: (profile: string | null) => void }) {
  const s = props.status;
  const own = profileOptions(s);
  const mine = (s.profiles ?? []).find((p) => `profile:${p.id}` === props.profile);
  const label = selectedLabel(s);
  return (
    <Dropdown<string>
      ariaLabel="这个子对话的预设"
      align="end"
      value={mine ? props.profile! : ""}
      options={[{ value: "", label: "柚子现在选的" }, ...own]}
      onChange={(v) => props.onChange(v || null)}
      renderTrigger={(_, open) => <MenuFace dot={mine ? (mine.model.startsWith("cloud:") ? "cloud" : "off") : label.dot} name={mine?.name ?? label.title} open={open} />}
    />
  );
}

const ACTION_LABEL: Record<IssueAction["kind"], string> = {
  retryStart: "重试",
  retryStop: "重试",
  refresh: "重试",
  openServerLog: "打开服务日志",
  openCatalog: "打开模型清单",
  openServiceLog: "打开服务日志",
};

/** A model-service problem: what happened, why, what next (raw output on hover). */
export function IssueNotice(props: { issue: Issue }) {
  const toast = useToast();
  const refresh = useRefreshStatus();
  const { issue } = props;
  const run = (a: IssueAction) => void youziApi.issueAction(a).then(refresh, (e) => toast(errorText(e), "error"));
  return (
    <div className="rounded-card border bg-card px-3 py-2 text-sm" title={issue.details ?? undefined}>
      <p className="font-bold text-destructive">{issue.title}</p>
      <p className="mt-0.5 text-muted-foreground">{issue.message}</p>
      <div className="mt-2 flex flex-wrap gap-2">
        {issue.actions.map((a, i) => (
          <Button key={i} className="py-1" onClick={() => run(a)}>
            {ACTION_LABEL[a.kind]}
          </Button>
        ))}
        {issue.kind !== "catalog" && (
          <Button variant="ghost" className="py-1" onClick={() => void youziApi.issueDismiss(issue.kind).then(refresh)}>
            关闭
          </Button>
        )}
      </div>
    </div>
  );
}
