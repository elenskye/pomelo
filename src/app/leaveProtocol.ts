// The save handshake shared by page navigation and actions which may replace an editor.
export type LeaveResult = "ok" | "failed" | "stay";
export type LeaveSaver = { leave(): Promise<LeaveResult>; stay(): void | Promise<void>; drop(): void | Promise<void>; native?: true };

export const saveAll = (savers: LeaveSaver[]) => Promise.all(savers.map(async (s) => {
  try { return await s.leave(); } catch { return "failed" as const; }
}));

export class LeaveProtocol {
  readonly savers = new Set<LeaveSaver>();
  busy = false;
  passing = false;
  saving: Promise<boolean> | null = null;

  async run(go: () => void | Promise<void>, dirty: () => boolean, ask: () => Promise<boolean>, frames: () => Promise<void>) {
    if (this.passing) { await go(); return true; }
    if (this.busy) return false;
    this.busy = true;
    const savers = [...this.savers];
    let went = false;
    this.saving = (async () => {
      const results = await saveAll(savers);
      if (results.includes("stay")) return false;
      const failed = results.includes("failed");
      if ((failed || dirty()) && !(await ask())) return false;
      if (failed) await Promise.all(savers.filter((_, i) => results[i] === "failed").map((s) => s.drop()));
      let action;
      this.passing = true;
      try { action = go(); } finally { this.passing = false; }
      await action;
      return true;
    })();
    try {
      went = await this.saving;
      if (went) await frames();
      return went;
    } finally {
      await Promise.allSettled(savers.filter((s) => !went || this.savers.has(s)).map(async (s) => s.stay()));
      this.saving = null;
      this.busy = false;
    }
  }
}
