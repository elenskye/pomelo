// 导出 / 导入 rows: one Pomelo data file (.json) for all modules. Rules live in Rust (transfer.rs).
import { useQueryClient } from "@tanstack/react-query";
import { open, save } from "@tauri-apps/plugin-dialog";
import { FileInput, FileOutput } from "@/shared/icons";
import { moduleLabel } from "@/app/modules";
import { localToday } from "@/shared/dates";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { api } from "@/shared/ipc";
import { Button } from "@/shared/ui";
import { Row } from "@/shared/sections";

const FILTERS = [{ name: "Pomelo 数据文件", extensions: ["json"] }];

export function ExportRow() {
  const toast = useToast();
  const run = async () => {
    const path = await save({ defaultPath: `pomelo-export-${localToday()}.json`, filters: FILTERS });
    if (!path) return;
    try {
      const r = await api.exportTo(path);
      toast(`已导出：${r.modules.map((m) => `${m.label} ${m.incoming} 条`).join("，")}`);
    } catch (e) {
      toast(errorText(e), "error");
    }
  };
  return (
    <Row
      label="导出"
      help="所有模块存成一个 .json，能再导入"
      actions={
        <Button onClick={() => void run()}>
          <FileOutput size={14} /> 导出…
        </Button>
      }
    />
  );
}

export function ImportRow() {
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();

  const run = async () => {
    const path = await open({ multiple: false, directory: false, filters: FILTERS });
    if (!path) return;
    try {
      const p = await api.importPreview(path);
      const overwrite = p.modules.some((m) => m.existing > 0);
      const ok = await confirm({
        title: overwrite ? "导入并覆盖现有数据？" : "导入这些数据？",
        confirmLabel: overwrite ? "覆盖导入" : "导入",
        danger: overwrite,
        message: (
          <ul className="space-y-1">
            {p.modules.map((m) => (
              <li key={m.key}>
                {m.label}：{m.incoming} 条
                {m.existing > 0 && <span className="text-destructive">，替换现有 {m.existing} 条</span>}
              </li>
            ))}
            {p.skipped.length > 0 && <li>跳过：{p.skipped.map(moduleLabel).join("、")}</li>}
            {overwrite && <li>覆盖前自动备份</li>}
          </ul>
        ),
      });
      if (!ok) return;
      const r = await api.importApply(path, overwrite);
      await qc.invalidateQueries();
      toast(`已导入：${r.modules.map((m) => `${m.label} ${m.incoming} 条`).join("，")}`);
    } catch (e) {
      toast(errorText(e), "error");
    }
  };

  return (
    <Row
      label="导入"
      help="文件里有的模块会整个替换"
      actions={
        <Button onClick={() => void run()}>
          <FileInput size={14} /> 选择文件…
        </Button>
      }
    >
      {confirmDialog}
    </Row>
  );
}
