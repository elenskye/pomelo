// 设置 → 柚子: model services (status, switch, stop), the embedding and rerank services, 使用记忆, 发给云端 (which modules'
// data a cloud model may get when 柚子 looks things up) and the helpers' two 模型预设. Keys are 设置 → API 接口 (Api.tsx), the
// models and profiles 设置 → 模型预设 (Profiles.tsx). Rules live in Rust (src-tauri/src/youzi).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useToast } from "@/shared/feedback";
import { Button, Switch } from "@/shared/ui";
import { MEMORY_ENABLED_KEY, youziApi, useYouziStatus, useRefreshStatus, type CloudData, type Helpers, type ServiceKind, type ServiceStatus, type YouziStatus } from "@/modules/youzi/api";
import { IssueNotice, ProfilePicker, StatusDot } from "@/modules/youzi/ModelMenu";
import { searchApi } from "@/shared/searchApi";
import { Path, Row, Section } from "./layout";
import { StorageRow } from "./YouziStorage";
import { useTabs } from "@/app/tabs";
import { useLibrary } from "@/modules/youzi/api";
import { showArchived } from "@/modules/youzi/ConversationList";

const HELP =
  "本地模型、向量和重排服务由 ~/Documents/LLM 里的脚本和模型清单管理，柚子只启动、切换和停止它们，不改里面的文件；同一时间只运行一个本地模型；退出柚儿园时，柚子启动的本地模型、向量和重排服务都会停掉。";
const CLOUD_HELP = "选云端模型时，这一轮的消息会发给那家服务。";
const SERVICE: Record<ServiceKind, { label: string; port: number; use: string }> = {
  embedding: { label: "向量服务", port: 8081, use: "挑选记忆、给资料建索引时" },
  rerank: { label: "重排服务", port: 8082, use: "给搜索结果重新排序时" },
};

function ServiceRow(props: { kind: ServiceKind; status: ServiceStatus }) {
  const toast = useToast();
  const refresh = useRefreshStatus();
  const { kind, status: s } = props;
  const meta = SERVICE[kind];
  const act = (a: "start" | "stop") => void youziApi.service(kind, a).then(refresh, (e) => toast(errorText(e), "error"));
  const choose = (key: string) => void youziApi.serviceModel(kind, key).then(refresh, (e) => toast(errorText(e), "error"));
  return (
    <>
      <Row
        label={meta.label}
        help={`127.0.0.1:${meta.port}，${meta.use}自动启动；柚子启动的闲置 30 分钟后自动停。模型从 ~/Documents/LLM 的模型清单里选${kind === "embedding" ? "，换了会在后台重算搜索用的向量" : ""}。`}
        actions={
          s.model && (
            <>
              <Dropdown<string> value={s.model.key} options={s.models.map((m) => ({ value: m.key, label: m.name }))} onChange={choose} ariaLabel={`${meta.label}的模型`} />
              {s.state === "stopped" ? (
                <Button disabled={s.working} onClick={() => act("start")}>
                  启动
                </Button>
              ) : (
                <Button disabled={s.working} onClick={() => act("stop")}>
                  停止
                </Button>
              )}
            </>
          )
        }
      >
        {s.model ? s.text : <span className="text-muted-foreground">模型清单里没有</span>}
      </Row>
      {s.issue && (
        <div className="border-b px-4 py-3">
          <IssueNotice issue={s.issue} />
        </div>
      )}
    </>
  );
}
/** Starts (or switches to, or stops) a local model; which 模型预设 uses it is 设置 → 模型预设's. */
function LocalMenu(props: { status: YouziStatus }) {
  const toast = useToast();
  const refresh = useRefreshStatus();
  const s = props.status;
  const busy = s.local.working || s.active.some((a) => a.model.startsWith("local:"));
  const fail = (e: unknown) => toast(errorText(e), "error");
  if (!s.local.models.length) return null;
  return (
    <Dropdown<string>
      ariaLabel="本地模型"
      align="end"
      value={s.local.active?.key ?? ""}
      placeholder="启动一个"
      options={s.local.models.map((m) => ({ value: m.key, label: m.name }))}
      actions={s.local.active && !busy ? [{ label: "停止本地模型", onSelect: () => void youziApi.stopModel().then(refresh, fail) }] : []}
      onChange={(key) => void youziApi.select(`local:${key}`).then(refresh, fail)}
    />
  );
}

const CLOUD_DATA_KEY = ["youzi", "data-cloud"];

/** Which modules' data may go to cloud models (the rest only to the local model). */
function CloudDataRow() {
  const qc = useQueryClient();
  const toast = useToast();
  const list = useQuery({ queryKey: CLOUD_DATA_KEY, queryFn: youziApi.dataCloud }).data;
  if (!list) return null;
  const toggle = (m: CloudData) =>
    void youziApi.dataCloudSet(m.module, !m.allowed).then(
      () => qc.invalidateQueries({ queryKey: CLOUD_DATA_KEY }),
      (e) => toast(errorText(e), "error"),
    );
  return (
    <Row label="发给云端" help="选云端模型时，柚子只查选中的模块，查到的内容会发给那家服务；没选中的只给本地模型。钱来钱往的收支和资产分开选，导入账单的 AI 跟着收支。芝麻开门和模块坞里隐藏的模块，柚子都不读。">
      <div className="flex flex-wrap gap-1.5">
        {list.map((m) => (
          <button
            key={m.module}
            type="button"
            aria-pressed={m.allowed}
            onClick={() => toggle(m)}
            className={`rounded-full border px-2.5 py-0.5 text-xs transition-colors duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring ${
              m.allowed ? "border-transparent bg-accent text-accent-foreground" : "text-muted-foreground hover:bg-muted"
            }`}
          >
            {m.label}
          </button>
        ))}
      </div>
    </Row>
  );
}

const count = (n: number) => n.toLocaleString("zh-CN");

function SearchIndexRow() {
  const q = useQuery({
    queryKey: ["search", "index"],
    queryFn: searchApi.indexStatus,
    refetchInterval: (q) => (q.state.data?.filling || q.state.data?.rebuilding ? 1000 : 3000),
    refetchIntervalInBackground: true,
  });
  const s = q.data;
  if (!s) return null;
  const left = s.records - s.done;
  const text = s.rebuilding || s.filling ? `正在算向量 ${count(s.done)} / ${count(s.records)}` : left > 0 ? `${count(s.records)} 条 · ${count(left)} 条待补算` : `${count(s.records)} 条 · 已全部算好`;
  return (
    <Row
      label="搜索索引"
      help="从各模块的记录和柚子的对话算出来的搜索用的数据（按字找的索引和按意思找的向量；芝麻开门不算进去），单独存在数据目录的 search.db 里，不进备份和导出，删掉会自动重建。改过的记录，在按意思搜索时或向量服务开着时补算向量。"
    >
      <span className="flex flex-col">
        <span>
          {text}
          <span className="text-xs text-muted-foreground"> · {(s.bytes / 1048576).toFixed(1)} MB</span>
        </span>
        {s.error && <span className="text-xs text-destructive">{s.error}</span>}
      </span>
    </Row>
  );
}

const ASSIST_MODELS = ["youzi", "assistModels"];

/** 面板帮手: two 模型预设, 写 (润色, 见字如面's 润色 and 续写, 呦呦漫游's English) and 填 (the rest). */
function AssistRow() {
  const qc = useQueryClient();
  const toast = useToast();
  const helpers = useQuery({ queryKey: ASSIST_MODELS, queryFn: youziApi.assistModels }).data;
  if (!helpers) return null;
  const set = (helper: keyof Helpers, model: string | null) => void youziApi.assistModelSet(helper, model).then((v) => qc.setQueryData(ASSIST_MODELS, v), (e) => toast(errorText(e), "error"));
  const label = "text-xs text-muted-foreground";
  return (
    <Row label="面板帮手" help="「写」：润色、见字如面的润色和续写、呦呦漫游的英文标题和摘要；「填」：一句话填好、贴 JD、拆子任务、补全书影信息、打包清单。思不思考、多用力跟着预设。">
      <div className="flex flex-wrap items-center gap-x-8 gap-y-2.5">
        <div className="flex items-center gap-3">
          <span className={label}>写</span>
          <ProfilePicker label="面板帮手 · 写" follow="柚子现在选的" value={helpers.write} onChange={(m) => set("write", m)} />
        </div>
        <div className="flex items-center gap-3">
          <span className={label}>填</span>
          <ProfilePicker label="面板帮手 · 填" follow="柚子现在选的" value={helpers.fill} onChange={(m) => set("fill", m)} />
        </div>
      </div>
    </Row>
  );
}

export function YouziSection() {
  const status = useYouziStatus().data;
  const info = useQuery({ queryKey: ["youzi", "info"], queryFn: youziApi.info }).data;
  const memoryOn = useQuery({ queryKey: MEMORY_ENABLED_KEY, queryFn: youziApi.memoryEnabled });
  const qc = useQueryClient();
  const toast = useToast();
  if (!status) return null;
  const local = status.local;
  return (
    <>
    <Section title="本地模型" help={HELP}>
      {status.mode === "mock" && (
        <Row label="模型" help="开发版只用模拟的模型：不启动、不切换你的模型，不连真实接口，也不碰钥匙串。">
          <span className="text-muted-foreground">模拟</span>
        </Row>
      )}
      <Row label="本地模型" actions={status.error ? undefined : <LocalMenu status={status} />}>
        <span className="flex items-center gap-2">
          <StatusDot dot={local.presentation.dot} />
          {local.presentation.title}
          {local.active && <span className="text-xs text-muted-foreground">{local.active.quant} · 上下文 {Math.round(local.active.context / 1024)}K</span>}
        </span>
      </Row>
      {local.issue && (
        <div className="border-b px-4 py-3">
          <IssueNotice issue={local.issue} />
        </div>
      )}
      <ServiceRow kind="embedding" status={status.embedding} />
      <ServiceRow kind="rerank" status={status.rerank} />
      <SearchIndexRow />
    </Section>
    <Section title="云端模型" help={CLOUD_HELP}>
      <CloudDataRow />
    </Section>
    <Section title="记忆和帮手">
      {memoryOn.data != null && (
        <Row
          label="使用记忆"
          help="发送时按问题从可用的记忆里挑选相关的几条（要用向量服务）。关掉后所有对话都不用记忆，记下的内容还在。"
          actions={
            <Switch
              label="使用记忆"
              checked={memoryOn.data}
              onChange={(on) =>
                void youziApi.memoryEnabledSet(on).then(
                  () => qc.invalidateQueries({ queryKey: ["youzi"] }),
                  (e) => toast(errorText(e), "error"),
                )
              }
            />
          }
        >
          <span className="text-muted-foreground">{memoryOn.data ? "开" : "关"}</span>
        </Row>
      )}
      <AssistRow />
    </Section>
    <Section title="柚子的数据">
      {info && (
        <Row label="数据库" help="柚子的对话和设置单独存在这个文件里，和生活数据分开备份、分开恢复。">
          <Path value={info.dbPath} />
          <span className="ml-2 text-xs text-muted-foreground">版本 {info.schemaVersion ?? "—"}</span>
        </Row>
      )}
      <StorageRow />
      <ArchivedRow />
    </Section>
    </>
  );
}

/** 归档的对话: how many, and a way to them (柚子's list, 归档 unfolded). */
function ArchivedRow() {
  const n = useLibrary().data?.archived.length ?? 0;
  const tabs = useTabs();
  return (
    <Row
      label="归档的对话"
      actions={
        n > 0 && (
          <Button
            variant="ghost"
            onClick={() => {
              showArchived();
              tabs.open("/youzi");
            }}
          >
            在柚子里看
          </Button>
        )
      }
    >
      <span className="text-muted-foreground">{n ? `${n} 段` : "没有"}</span>
    </Row>
  );
}
