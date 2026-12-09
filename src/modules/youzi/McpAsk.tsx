// Muse's sign-in (2.1 P5, Rust mcp/oauth.rs · remote.rs): a client waiting at /authorize (only in the window 连接 opened)
// is asked here, over any page, with the 4-digit code its waiting page shows too — 允许 gives it a code, 拒绝 (or
// closing) sends it back refused. Rust brings the window forward and says `mcp-ask`.
import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Modal } from "@/shared/Modal";
import { youziApi } from "@/modules/youzi/api";

export const MCP_ASKS_KEY = ["youzi", "mcp-asks"];

export function McpAsk() {
  const qc = useQueryClient();
  const toast = useToast();
  const asks = useQuery({ queryKey: MCP_ASKS_KEY, queryFn: youziApi.mcpAsks, staleTime: Infinity }).data ?? [];
  useEffect(() => {
    const off = listen("mcp-ask", () => void qc.invalidateQueries({ queryKey: MCP_ASKS_KEY }));
    return () => void off.then((f) => f());
  }, [qc]);
  const ask = asks[0];
  if (!ask) return null;
  const answer = (allow: boolean) =>
    void youziApi.mcpAnswer(ask.id, allow).then(
      () => (qc.invalidateQueries({ queryKey: MCP_ASKS_KEY }), qc.invalidateQueries({ queryKey: ["youzi", "mcp"] })),
      (e) => (toast(errorText(e), "error"), qc.invalidateQueries({ queryKey: MCP_ASKS_KEY })),
    );
  return (
    <Modal key={ask.id} title={`${ask.name} 要读柚儿园`} error={null} cancelLabel="拒绝" submitLabel="允许" onClose={() => answer(false)} onSubmit={(e) => (e.preventDefault(), answer(true))}>
      <p className="text-center font-mono text-4xl font-semibold tracking-[0.3em] tabular-nums" aria-label="配对码">
        {ask.pair}
      </p>
      <p className="text-center font-mono text-xs text-muted-foreground">{ask.host}</p>
    </Modal>
  );
}
