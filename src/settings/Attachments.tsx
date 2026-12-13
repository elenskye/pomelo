// 设置 → 数据 → 附件: how much the copies take; copies no note / task / goal / article uses can be cleaned up (to the Trash,
// attachments.rs). Counted afresh each time the page opens: what is unused changes with every edit elsewhere.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ATTACHMENTS_KEY, attachmentsApi, fileSize } from "@/shared/attachments/api";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button } from "@/shared/ui";
import { Row } from "@/shared/sections";

export function AttachmentsRow() {
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const usage = useQuery({ queryKey: [...ATTACHMENTS_KEY, "usage"], queryFn: attachmentsApi.usage, staleTime: 0, gcTime: 0 }).data;
  if (!usage) return null;
  const clean = async () => {
    const ok = await confirm({
      title: `${usage.unused} 个没用到的附件移到废纸篓？`,
      message: `共 ${fileSize(usage.unusedBytes)}`,
      confirmLabel: "移到废纸篓",
    });
    if (!ok) return;
    try {
      const n = await attachmentsApi.clean();
      toast(`${n} 个附件已移到废纸篓`);
      void qc.invalidateQueries({ queryKey: ATTACHMENTS_KEY });
    } catch (e) {
      toast(errorText(e), "error");
    }
  };
  return (
    <Row
      label="附件"
      help="存在 attachments 文件夹，不进每日备份"
      actions={usage.unused > 0 ? <Button onClick={() => void clean()}>清理没用到的</Button> : undefined}
    >
      {usage.files} 个 · {fileSize(usage.bytes)}
      {usage.unused > 0 && <span className="ml-2 text-xs text-muted-foreground">{usage.unused} 个没用到（{fileSize(usage.unusedBytes)}）</span>}
      {confirmDialog}
    </Row>
  );
}
