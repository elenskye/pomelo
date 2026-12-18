// 柚子 → 手册 → 服务 → 柚子的数据 → 空间: sizes, deleting stored copies / unknown files, cleaning old empty 子对话
// (rules in Rust youzi/storage.rs).
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { HardDrive, Trash2 } from "@/shared/icons";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, IconButton } from "@/shared/ui";
import { byteText, fileDetail, youziApi, type StoredFile } from "@/modules/youzi/api";
import { FileBadge, Panel, openFile } from "@/modules/youzi/Files";
import { Row } from "@/shared/sections";

const STORAGE_KEY = ["youzi", "storage"];

/** What the space is made of; the 撤销 copies only when there are any. */
const parts = (u: { dbBytes: number; filesBytes: number; undoBytes: number }) => [`数据库 ${byteText(u.dbBytes)}`, `附件和资料 ${byteText(u.filesBytes)}`, u.undoBytes > 0 && `撤销副本 ${byteText(u.undoBytes)}`].filter(Boolean).join(" · ");

function StorageDialog(props: { onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const u = useQuery({ queryKey: STORAGE_KEY, queryFn: youziApi.storage, refetchOnMount: "always" }).data;
  const act = (p: Promise<unknown>, done?: string) =>
    void p.then(
      () => {
        void qc.invalidateQueries({ queryKey: ["youzi"] });
        if (done) toast(done);
      },
      (e) => toast(errorText(e), "error"),
    );
  const removeFile = async (f: StoredFile) => {
    const ok = await confirm({
      title: `删除「${f.name}」？`,
      confirmLabel: "删除",
      danger: true,
      message:
        f.messages > 0 || f.knowledge > 0 ? (
          <ul className="space-y-1">
            {f.messages > 0 && <li>{f.messages} 个问题里显示「已删除」</li>}
            {f.knowledge > 0 && <li>知识库里的这个网页和索引也删掉</li>}
          </ul>
        ) : undefined,
    });
    if (ok) act(youziApi.storageDeleteFile(f.id));
  };
  const removeStray = async (name: string) => {
    if (await confirm({ title: `删除「${name}」？`, confirmLabel: "删除", danger: true })) act(youziApi.storageDeleteStray(name));
  };
  const uses = (f: StoredFile) => [f.messages > 0 && `用于 ${f.messages} 个问题`, f.knowledge > 0 && "知识库"].filter(Boolean).join(" · ") || "没有用到";
  const head = "px-2 pt-3 pb-1 text-xs text-muted-foreground";
  return (
    <Panel title="空间管理" onClose={props.onClose}>
      {u && (
        <div className="-m-1 min-h-40 overflow-y-auto p-1">
          <div className="px-3 pb-3">
            <p className={head}>{parts(u)}</p>
            <div className="flex items-center gap-3 rounded-control px-2 py-2">
              <p className="min-w-0 flex-1 text-sm">30 天没动过的空子对话 {u.emptySessions} 个</p>
              <Button className="py-1" disabled={!u.emptySessions} onClick={() => act(youziApi.storageCleanEmpty(), `已清理 ${u.emptySessions} 个空子对话`)}>
                清理
              </Button>
            </div>
            <p className={head}>附件和资料</p>
            {!u.files.length && <p className="px-2 py-4 text-center text-sm text-muted-foreground">暂无文件</p>}
            {u.files.map((f) => (
              <div key={f.id} className="flex items-center gap-3 rounded-control px-2 py-2 hover:bg-muted/50">
                <FileBadge format={f.format} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm">{f.name}</p>
                  <p className="text-xs text-muted-foreground">
                    {f.bytes ? byteText(f.bytes) : fileDetail(f)} · {uses(f)}
                  </p>
                </div>
                <Button className="py-1" onClick={() => openFile(f.id, toast)}>
                  打开
                </Button>
                <IconButton label={`删除「${f.name}」`} tip="删除" danger onClick={() => void removeFile(f)}>
                  <Trash2 size={14} />
                </IconButton>
              </div>
            ))}
            {u.strays.length > 0 && (
              <>
                <p className={head}>没有记录的文件</p>
                {u.strays.map((s) => (
                  <div key={s.name} className="flex items-center gap-3 rounded-control px-2 py-2 hover:bg-muted/50">
                    <div className="min-w-0 flex-1">
                      <p className="truncate font-mono text-xs">{s.name}</p>
                      <p className="text-xs text-muted-foreground">{byteText(s.bytes)}</p>
                    </div>
                    <IconButton label={`删除「${s.name}」`} tip="删除" danger onClick={() => void removeStray(s.name)}>
                      <Trash2 size={14} />
                    </IconButton>
                  </div>
                ))}
              </>
            )}
          </div>
        </div>
      )}
      {confirmDialog}
    </Panel>
  );
}

export function StorageRow() {
  const [open, setOpen] = useState(false);
  const u = useQuery({ queryKey: STORAGE_KEY, queryFn: youziApi.storage, refetchOnMount: "always" }).data;
  if (!u) return null;
  return (
    <Row
      label="空间"
      help="附件存在 youzi-files 文件夹，不进每日备份"
      actions={
        <Button onClick={() => setOpen(true)}>
          <HardDrive size={14} /> 管理…
        </Button>
      }
    >
      {byteText(u.dbBytes + u.filesBytes + u.undoBytes)}
      <span className="ml-2 text-xs text-muted-foreground">{parts(u)}</span>
      {open && <StorageDialog onClose={() => setOpen(false)} />}
    </Row>
  );
}
