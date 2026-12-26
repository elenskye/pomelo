import { useEffect, useMemo, useState, type FormEvent } from "react";
import { Plus, X } from "@/shared/icons";
import { useFollowingDraft } from "@/shared/draft";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { useKinds, UNCATEGORIZED } from "@/shared/kinds/api";
import { currentYear, YearInput } from "@/shared/MonthInput";
import { SidePanel } from "@/shared/panel";
import { StarRating } from "@/shared/StarRating";
import { STATUS_ORDER, type StatusCode } from "@/shared/status";
import { Field, IconButton, Segmented, TextArea, TextInput } from "@/shared/ui";
import { BacklinkList } from "@/shared/links/LinkParts";
import { useItemMutations } from "./api";
import { runName, type CollectionApi, type CollectionConfig, type Item, type ItemPatch, type Reread } from "./types";

type Draft = {
  title: string;
  creator: string;
  country: string;
  kindId: number | null;
  platformId: number | null;
  status: StatusCode;
  rating: number | null;
  finishedYear: string | null;
  note: string;
  rereads: Reread[];
};

const toDraft = (it: Item | null, defaultKindId: number | null, firstStatus: StatusCode): Draft => ({
  title: it?.title ?? "",
  creator: it?.creator ?? "",
  country: it?.country ?? "",
  kindId: it ? it.kindId : defaultKindId,
  platformId: it?.platformId ?? null,
  status: it?.status ?? firstStatus,
  rating: it?.rating ?? null,
  finishedYear: it?.finishedYear ?? null,
  note: it?.note ?? "",
  rereads: it?.rereads ?? [],
});

// Full form → every key explicit, so Rust won't auto-fill the year behind the user's back. Only the fields the
// module has (Rust refuses others).
const toPatch = (d: Draft, config: CollectionConfig): ItemPatch => ({
  title: d.title,
  ...(config.noCreator ? {} : { creator: d.creator.trim() || null }),
  country: d.country.trim() || null,
  kindId: d.kindId,
  ...(config.platforms ? { platformId: d.platformId } : {}),
  status: d.status,
  rating: d.rating,
  finishedYear: d.finishedYear,
  note: d.note.trim() || null,
  rereads: d.rereads,
});

/** Right-side overlay editor. `item === null` = create mode. */
export function CollectionPanel(props: {
  config: CollectionConfig;
  api: CollectionApi;
  item: Item | null;
  creators: string[];
  countries: string[];
  onClose: () => void; // user-initiated (page checks unsaved changes)
  onDone: () => void; // after save/delete
  onDirtyChange: (dirty: boolean) => void;
  onManageKinds: () => void;
  onManagePlatforms?: () => void;
}) {
  const { config, item } = props;
  const isNew = item === null;
  const { data: kinds = [] } = useKinds(config.moduleId);
  const { data: platforms = [] } = useKinds(config.platforms?.module ?? "", !!config.platforms);
  const order = config.statuses ?? STATUS_ORDER;
  const defaultKindId = kinds[0]?.id ?? null;
  const initial = useMemo(() => toDraft(item, defaultKindId, order[0]), [item, defaultKindId]); // eslint-disable-line react-hooks/exhaustive-deps
  const [d, setD] = useFollowingDraft(initial);
  const [error, setError] = useState<string | null>(null);
  const { create, update, remove } = useItemMutations(props.api);
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const listId = (f: string) => `${config.moduleId}-${f}`;

  const dirty = JSON.stringify(d) !== JSON.stringify(initial);
  useEffect(() => {
    props.onDirtyChange(dirty);
  }, [dirty]); // eslint-disable-line react-hooks/exhaustive-deps

  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const setStatus = (status: StatusCode) =>
    setD((x) => ({
      ...x,
      status,
      // mirror the Rust rule visibly: becoming done with no year → this year (user can change it)
      finishedYear: status === "done" && x.status !== "done" && !x.finishedYear ? currentYear() : x.finishedYear,
    }));

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      if (isNew) await create.mutateAsync(toPatch(d, config));
      else if (dirty) await update.mutateAsync({ id: item.id, patch: toPatch(d, config) });
      toast(isNew ? `已添加《${d.title.trim()}》` : "已保存");
      props.onDone();
    } catch (err) {
      setError(errorText(err));
    }
  };

  const del = async () => {
    if (!item) return;
    const ok = await confirm({
      title: `删除《${item.title}》？`,
      confirmLabel: "删除",
      danger: true,
    });
    if (!ok) return;
    try {
      await remove.mutateAsync(item.id);
      toast(`已删除《${item.title}》`);
      props.onDone();
    } catch (err) {
      setError(errorText(err));
    }
  };

  return (
    <SidePanel
      title={isNew ? config.newLabel : "编辑"}
      onClose={props.onClose}
      onSubmit={save}
      onDelete={item ? () => void del() : undefined}
      error={error}
      meta={item && `添加于 ${new Date(item.createdAt).toLocaleDateString("zh-CN")}`}
      extra={
        <>
          <datalist id={listId("creators")}>
            {props.creators.map((a) => (
              <option key={a} value={a} />
            ))}
          </datalist>
          <datalist id={listId("countries")}>
            {props.countries.map((c) => (
              <option key={c} value={c} />
            ))}
          </datalist>
          {confirmDialog}
        </>
      }
    >
      <Field label={config.titleLabel}>
        <TextInput autoFocus value={d.title} onChange={(e) => set("title", e.target.value)} placeholder="必填" />
      </Field>
      {!config.noCreator && (
        <Field label={config.creatorLabel}>
          <TextInput
            list={listId("creators")}
            value={d.creator}
            onChange={(e) => set("creator", e.target.value)}
          />
        </Field>
      )}
      <Field label="类型">
        <div className="w-fit">
          <Dropdown
            ariaLabel="类型"
            value={d.kindId}
            onChange={(v) => set("kindId", v)}
            options={[...kinds.map((k) => ({ value: k.id as number | null, label: k.name })), { value: null, label: UNCATEGORIZED }]}
            actions={[{ label: "管理类型…", onSelect: props.onManageKinds }]}
          />
        </div>
      </Field>
      {config.platforms && (
        <Field label={config.platforms.noun}>
          <Dropdown
            ariaLabel={config.platforms.noun}
            value={d.platformId}
            onChange={(v) => set("platformId", v)}
            options={[...platforms.map((k) => ({ value: k.id as number | null, label: k.name })), { value: null, label: "不填" }]}
            actions={props.onManagePlatforms ? [{ label: `管理${config.platforms.noun}…`, onSelect: props.onManagePlatforms }] : []}
          />
        </Field>
      )}
      <Field label="国家">
        <TextInput list={listId("countries")} value={d.country} onChange={(e) => set("country", e.target.value)} />
      </Field>
      <Field label="状态">
        <div className="w-fit">
          <Segmented
            ariaLabel="状态"
            value={d.status}
            options={order.map((s) => ({ value: s, label: config.statusLabels[s] }))}
            onChange={setStatus}
          />
        </div>
      </Field>
      <Field label="尝尝咸淡">
        <div className="w-fit">
          <StarRating size={20} value={d.rating} onChange={(v) => set("rating", v)} />
        </div>
      </Field>
      {config.runs ? (
        // 周目: the first time through is the 完成时间; each one after it a row (year, stars, ×)
        <Field label="完成时间">
          <div className="space-y-2">
            <div className="flex w-fit items-center gap-3">
              <span className="w-12 shrink-0 text-sm">{runName(1)}</span>
              <YearInput value={d.finishedYear} onChange={(v) => set("finishedYear", v)} />
            </div>
            {d.rereads.map((r, i) => {
              const put = (p: Partial<Reread>) => set("rereads", d.rereads.map((x, j) => (j === i ? { ...x, ...p } : x)));
              return (
                <div key={i} className="flex items-center gap-3">
                  <span className="w-12 shrink-0 text-sm">{runName(i + 2)}</span>
                  <YearInput clearable={false} value={r.year} onChange={(year) => put({ year })} />
                  <StarRating size={16} value={r.rating} onChange={(rating) => put({ rating })} />
                  <span className="flex-1" />
                  <IconButton label={`去掉${runName(i + 2)}`} danger onClick={() => set("rereads", d.rereads.filter((_, j) => j !== i))}>
                    <X size={14} />
                  </IconButton>
                </div>
              );
            })}
            {(d.status === "done" || d.finishedYear || d.rereads.length > 0) && (
              <button type="button" onClick={() => set("rereads", [...d.rereads, { year: currentYear(), rating: null }])} className="flex items-center gap-1 text-sm text-primary hover:underline">
                <Plus size={14} /> {config.rereadAdd}
              </button>
            )}
          </div>
        </Field>
      ) : (
        <Field label="完成时间">
          <div className="w-fit">
            <YearInput value={d.finishedYear} onChange={(v) => set("finishedYear", v)} />
          </div>
        </Field>
      )}
      {!config.runs && (d.status === "done" || d.rereads.length > 0) && (
        <Field label={config.rereadLabel}>
          <div className="space-y-2">
            {d.rereads.map((r, i) => {
              const put = (p: Partial<Reread>) => set("rereads", d.rereads.map((x, j) => (j === i ? { ...x, ...p } : x)));
              return (
                <div key={i} className="flex items-center gap-3">
                  <YearInput clearable={false} value={r.year} onChange={(year) => put({ year })} />
                  <StarRating size={16} value={r.rating} onChange={(rating) => put({ rating })} />
                  <span className="flex-1" />
                  <IconButton label={`删掉这次${config.rereadLabel}`} danger onClick={() => set("rereads", d.rereads.filter((_, j) => j !== i))}>
                    <X size={14} />
                  </IconButton>
                </div>
              );
            })}
            <button
              type="button"
              onClick={() => set("rereads", [...d.rereads, { year: currentYear(), rating: null }])}
              className="flex items-center gap-1 text-sm text-primary hover:underline"
            >
              <Plus size={14} /> {config.rereadAdd}
            </button>
          </div>
        </Field>
      )}
      <Field label="备注">
        <TextArea rows={5} value={d.note} onChange={(e) => set("note", e.target.value)} />
      </Field>
      {item && <BacklinkList module={config.moduleId} id={item.id} />}
    </SidePanel>
  );
}
