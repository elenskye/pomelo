// One AI function's row on an assistant's settings page (Rater's, Seeker's): its 模型预设 (or 跟默认, when `fallback` is
// given; the profile says how it thinks).
import { Row } from "@/settings/layout";
import { ProfilePicker } from "../ModelMenu";

type ModelChoice = { model: string | null };

export function ModelRow(props: { label: string; name?: string; choice: ModelChoice | null; fallback?: ModelChoice; onChange: (c: ModelChoice | null) => void }) {
  const name = props.name ?? props.label;
  return (
    <Row label={props.label}>
      <ProfilePicker
        block
        label={`${name} · 模型`}
        follow={props.fallback ? "跟默认" : "柚子现在选的"}
        markGone={!!props.fallback}
        value={props.choice?.model ?? null}
        onChange={(model) => props.onChange(props.fallback && !model ? null : { model })}
      />
    </Row>
  );
}
