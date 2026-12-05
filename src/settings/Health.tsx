// 设置 → 体检 (rules in Rust health.rs): records worth a look, listed by what's wrong (only what has some; all clear: a
// happy 柚子); each opens its record the way ⌘K does.
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useTabs } from "@/app/tabs";
import { moduleById } from "@/app/modules";
import type { Hit } from "@/shared/open";
import { Mark, markSvg } from "@/shared/marks";
import { PageHeader } from "@/shared/ui";
import { Section } from "@/shared/sections";

type Group = { key: string; title: string; total: number; items: Hit[] };

function useHealth() {
  return useQuery({ queryKey: ["health"], queryFn: () => invoke<Group[]>("health_check"), refetchOnMount: "always" });
}

export default function HealthPage() {
  const tabs = useTabs();
  const groups = useHealth().data;
  if (!groups) return null;
  const found = groups.filter((g) => g.total > 0);
  const happy = markSvg("pomelo-happy");
  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <PageHeader title="体检" />
      {found.length === 0 && (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 pb-16">
          {happy && <Mark svg={happy} size={64} />}
          <p className="text-lg">都好</p>
        </div>
      )}
      <div className="px-8 py-4">
        {found.map((g) => (
          <Section key={g.key} title={`${g.title} · ${g.total}`}>
            <ul className="divide-y">
              {g.items.map((h) => {
                const m = moduleById(h.module);
                const Icon = m.icon;
                return (
                  <li key={`${h.module}:${h.kind}:${h.id}`}>
                    <button type="button" onClick={() => tabs.open(`/${h.module}`, { open: h })} className="flex w-full items-center gap-2.5 px-4 py-2 text-left text-sm outline-none first:rounded-t-card last:rounded-b-card hover:bg-muted/70 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset">
                      <Icon size={14} className="shrink-0" style={{ color: m.color }} />
                      <span className="min-w-0 truncate">{h.title}</span>
                      {h.detail && <span className="ml-auto shrink-0 pl-4 text-xs text-muted-foreground">{h.detail}</span>}
                    </button>
                  </li>
                );
              })}
              {g.total > g.items.length && <li className="px-4 py-2 text-xs text-muted-foreground">还有 {g.total - g.items.length} 条</li>}
            </ul>
          </Section>
        ))}
      </div>
    </div>
  );
}
