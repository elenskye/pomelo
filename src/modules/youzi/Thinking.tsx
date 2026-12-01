// 思考 (rules in Rust: cloud.rs `Think`, profiles.rs): what a model can do about thinking, as 设置 → 模型预设 names it.
// How a call thinks and how hard is its 模型预设's: nothing else switches it.
import type { Think } from "./api";

export const THINK_LABELS: Record<Think, string> = { never: "不能思考", switch: "能开关", always: "只能思考" };
