// 设置 → API 接口: the six interfaces' keys (keychain only: shown as 已保存, never read back; rules in Rust cloud.rs).
// Nothing else: models and how they're called are 设置 → 模型预设.
import { useState, type FormEvent } from "react";
import { errorText, useToast } from "@/shared/feedback";
import { Button, TextInput } from "@/shared/ui";
import { SERVICE_NAMES, youziApi, useRefreshStatus, useYouziStatus, type Service } from "@/modules/youzi/api";
import { Row, Section } from "./layout";

const KEY_HELP = "Key 只存在这台 Mac 的钥匙串里，不进数据库、备份和导出，保存后也不会再显示出来。";
const SITE: Partial<Record<Service, string>> = { aliyun: "中国站（北京）", deepSeek: "中国站" };

function KeyRow(props: { service: Service; saved: boolean }) {
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const toast = useToast();
  const refresh = useRefreshStatus();
  const label = SERVICE_NAMES[props.service];
  const save = async (e: FormEvent) => {
    e.preventDefault();
    try {
      await youziApi.keySave(props.service, value);
      setValue("");
      setEditing(false);
      void refresh();
      toast(`已保存 ${label} 的 Key`);
    } catch (err) {
      toast(errorText(err), "error");
    }
  };
  const remove = () => void youziApi.keyRemove(props.service).then(refresh, (e) => toast(errorText(e), "error"));
  const site = SITE[props.service] && <span className="ml-2 text-xs text-muted-foreground">{SITE[props.service]}</span>;
  if (editing || !props.saved)
    return (
      <Row label={label}>
        <form onSubmit={save} className="flex items-center gap-2">
          <TextInput type="password" autoComplete="off" aria-label={`${label} API Key`} placeholder="API Key" value={value} onChange={(e) => setValue(e.target.value)} className="max-w-72 font-mono" />
          <Button type="submit" variant="primary" disabled={!value.trim()}>
            保存
          </Button>
          {editing && <Button onClick={() => (setEditing(false), setValue(""))}>取消</Button>}
          {site}
        </form>
      </Row>
    );
  return (
    <Row
      label={label}
      actions={
        <>
          <Button onClick={() => setEditing(true)}>更新</Button>
          <Button variant="ghost-danger" onClick={remove}>
            移除
          </Button>
        </>
      }
    >
      Key 已保存{site}
    </Row>
  );
}

export function ApiSection() {
  const status = useYouziStatus().data;
  if (!status) return null;
  return (
    <Section title="API 接口" help={KEY_HELP}>
      {status.mode === "mock" && (
        <Row label="开发版" help="开发版不连真实接口：每个接口都有一个假的 Key，模型的回答是模拟的。">
          <span className="text-muted-foreground">模拟</span>
        </Row>
      )}
      {status.keys.map((k) => (
        <KeyRow key={k.service} service={k.service} saved={k.saved} />
      ))}
    </Section>
  );
}
