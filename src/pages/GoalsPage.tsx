import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Archive, Check, ChevronDown, GripVertical, MoreHorizontal, Pencil, Trash2 } from "lucide-react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  DndContext, KeyboardSensor, PointerSensor, closestCenter, useSensor, useSensors, type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext, arrayMove, rectSortingStrategy, sortableKeyboardCoordinates, useSortable,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { api } from "@/lib/api";
import { qk } from "@/lib/queryKeys";
import { useAccounts } from "@/lib/queries";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { TxForm } from "@/components/transactions/TxForm";
import { formatDateHuman, formatMinor, parseMinor } from "@/lib/money";
import { Input } from "@/components/ui/input";
import { RichSelect } from "@/components/ui/rich-select";
import { Field } from "@/components/ui/field";
import { ColorSwatches } from "@/components/ui/color-swatches";
import { RefreshButton } from "@/components/RefreshButton";
import { toast } from "@/stores/toast";
import { cn } from "@/lib/utils";

interface GoalRow {
  id: string; name: string; targetMinor: number; currentMinor: number;
  currency: string; deadline?: string | null; color: string; archived: number;
  accountId?: string | null; sort?: number;
}

type Block = "active" | "overdue" | "done" | "archive";
const BLOCKS: Block[] = ["active", "overdue", "done", "archive"];

function daysLeft(deadline?: string | null): number | null {
  if (!deadline) return null;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  return Math.round((new Date(`${deadline}T00:00:00`).getTime() - today.getTime()) / 86_400_000);
}

function useOutsideClose(open: boolean, onClose: () => void) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) onClose(); };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    document.addEventListener("mousedown", down);
    document.addEventListener("keydown", key);
    return () => { document.removeEventListener("mousedown", down); document.removeEventListener("keydown", key); };
  }, [open, onClose]);
  return ref;
}

function MenuItem({ icon, children, onClick }: { icon: ReactNode; children: ReactNode; onClick: () => void }) {
  return (
    <button type="button" role="menuitem" onClick={onClick}
      className="flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-sm hover:bg-muted">
      {icon}{children}
    </button>
  );
}

interface CardProps {
  g: GoalRow; block: Block; current: number; accountName?: string;
  onOpen: () => void; onDeposit: () => void; onArchive: () => void;
  onRestore: () => void; onDelete: () => void;
}

function GoalCard({ g, block, current, accountName, onOpen, onDeposit, onArchive, onRestore, onDelete }: CardProps) {
  const { t } = useTranslation();
  const archived = block === "archive";
  const [menu, setMenu] = useState(false);
  const menuRef = useOutsideClose(menu, () => setMenu(false));
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: g.id, disabled: archived });
  const pct = g.targetMinor > 0 ? Math.min(100, Math.round((current / g.targetMinor) * 100)) : 0;
  const [shown, setShown] = useState(0);
  useEffect(() => {
    const id = requestAnimationFrame(() => setShown(pct));
    return () => cancelAnimationFrame(id);
  }, [pct]);

  const days = daysLeft(g.deadline);
  const left = Math.max(0, g.targetMinor - current);
  const hint = days == null || block === "done" ? null
    : days < 0 ? t("ui.goalsPage.overdueDays", { n: -days })
    : days === 0 ? t("ui.goalsPage.today") : t("ui.goalsPage.inDays", { n: days });

  const style: CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition: transition,
    borderLeftColor: g.color,
    zIndex: isDragging ? 20 : undefined,
  };
  const pick = (fn: () => void) => () => { setMenu(false); fn(); };

  return (
    <div
      ref={setNodeRef} style={style}
      onClick={archived ? undefined : onOpen}
      className={cn(
        "animate-fade-up relative cursor-pointer rounded-2xl border border-l-4 border-border bg-card p-4 shadow-sm transition-shadow hover:shadow-md",
        block === "done" && "ring-1 ring-emerald-500/40",
        block === "overdue" && "ring-1 ring-destructive/30",
        archived && "cursor-default opacity-70",
        isDragging && "shadow-xl ring-2 ring-primary/40",
      )}
    >
      <div className="mb-2 flex items-center gap-2">
        {!archived && (
          <button type="button" aria-label={t("ui.goalsPage.drag")} title={t("ui.goalsPage.drag")}
            onClick={(e) => e.stopPropagation()}
            className="-ml-1 shrink-0 cursor-grab touch-none rounded p-0.5 text-muted-foreground hover:text-foreground active:cursor-grabbing"
            {...attributes} {...listeners}>
            <GripVertical className="h-4 w-4" />
          </button>
        )}
        <span className="min-w-0 truncate font-medium">{g.name}</span>
        {accountName && (
          <span className="shrink-0 rounded-full bg-muted px-2 py-0.5 text-xs text-muted-foreground">{accountName}</span>
        )}
        {block === "done" && (
          <span className="ml-auto flex shrink-0 items-center gap-1 text-xs font-medium text-emerald-600">
            <Check className="h-3.5 w-3.5" />{t("ui.goalsPage.reached")}
          </span>
        )}
      </div>

      <div className="mb-2 h-2 overflow-hidden rounded-full bg-muted">
        <div className="h-2 rounded-full transition-[width] duration-700 ease-out motion-reduce:transition-none"
          style={{ width: `${shown}%`, background: g.color }} />
      </div>

      <div className="flex items-start gap-2 text-sm">
        <div className="min-w-0">
          <div className="truncate">
            {formatMinor(current, g.currency)} / {formatMinor(g.targetMinor, g.currency)} · {pct}%
          </div>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
            {block !== "done" && <span>{t("ui.goalsPage.left", { amount: formatMinor(left, g.currency) })}</span>}
            {g.deadline && (
              <span className={cn(block === "overdue" && "font-medium text-destructive")}>
                {t("ui.till")} {formatDateHuman(g.deadline)}{hint && ` · ${hint}`}
              </span>
            )}
          </div>
        </div>
        <div className="ml-auto flex shrink-0 items-center gap-0.5" onClick={(e) => e.stopPropagation()}>
          {archived ? (
            <>
              <Button size="sm" variant="ghost" className="whitespace-nowrap" onClick={onRestore}>{t("ui.restore")}</Button>
              <Button size="sm" variant="ghost" className="whitespace-nowrap text-destructive hover:text-destructive" onClick={onDelete}>
                <Trash2 className="mr-1 h-3.5 w-3.5" />{t("ui.goalsPage.deleteForever")}
              </Button>
            </>
          ) : (
            <>
              {g.accountId && block !== "done" && (
                <Button size="sm" variant="ghost" className="whitespace-nowrap" onClick={onDeposit}>{t("ui.deposit")}</Button>
              )}
              <div className="relative" ref={menuRef}>
                <Button size="icon-sm" variant="ghost" title={t("ui.goalsPage.more")} aria-label={t("ui.goalsPage.more")}
                  aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu((v) => !v)}>
                  <MoreHorizontal className="h-4 w-4" />
                </Button>
                {menu && (
                  <div role="menu" className="animate-fade-up absolute right-0 top-full z-30 mt-1 w-44 rounded-xl border border-border bg-card p-1 shadow-lg">
                    <MenuItem icon={<Pencil className="h-3.5 w-3.5" />} onClick={pick(onOpen)}>{t("ui.goalsPage.edit")}</MenuItem>
                    <MenuItem icon={<Archive className="h-3.5 w-3.5" />} onClick={pick(onArchive)}>{t("ui.goalsPage.toArchive")}</MenuItem>
                  </div>
                )}
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

interface SectionProps {
  title: string; count: number; defaultOpen?: boolean; tone?: string; children: ReactNode;
}

function Section({ title, count, defaultOpen = true, tone, children }: SectionProps) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <section className="space-y-2">
      <button type="button" onClick={() => setOpen((v) => !v)} aria-expanded={open}
        className={cn("flex items-center gap-1.5 text-sm font-medium text-muted-foreground hover:text-foreground", tone)}>
        <ChevronDown className={cn("h-4 w-4 transition-transform duration-300 motion-reduce:transition-none", !open && "-rotate-90")} />
        {title} <span className="text-xs font-normal">({count})</span>
      </button>
      <div className={cn(
        "grid transition-[grid-template-rows,opacity] duration-300 motion-reduce:transition-none",
        open ? "grid-rows-[1fr] opacity-100" : "grid-rows-[0fr] opacity-0",
      )}>
        <div className={cn("min-h-0", !open && "overflow-hidden")}>{children}</div>
      </div>
    </section>
  );
}

export function GoalsPage() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const key = qk.entity("goals");
  const list = useQuery({ queryKey: key, queryFn: () => api.entityList<GoalRow>("goals") });
  const accounts = useAccounts();
  const [editing, setEditing] = useState<Partial<GoalRow> | null>(null);
  const [depositing, setDepositing] = useState<GoalRow | null>(null);
  const [deleting, setDeleting] = useState<GoalRow | null>(null);
  const [targetStr, setTargetStr] = useState("");
  const [currentStr, setCurrentStr] = useState("");

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );

  const invalidate = () => {
    qc.invalidateQueries({ queryKey: qk.entityAll("goals") });
    qc.invalidateQueries({ queryKey: qk.entityAll("accounts") });
  };
  const save = useMutation({
    mutationFn: (g: Record<string, unknown>) => api.goalUpsert(g),
    onSuccess: () => { invalidate(); setEditing(null); },
  });
  const setArchived = useMutation({
    mutationFn: ({ id, archived }: { id: string; archived: number }) => api.goalUpsert({ id, archived }),
    onSuccess: invalidate,
  });
  const del = useMutation({
    mutationFn: (id: string) => api.entityDelete("goals", id),
    onSuccess: () => { invalidate(); setDeleting(null); },
  });
  const reorder = useMutation({
    mutationFn: (ids: string[]) => api.goalReorder(ids),
    onMutate: (ids) => {
      qc.setQueryData<GoalRow[]>(key, (rows) => {
        if (!rows) return rows;
        const pos = new Map(ids.map((id, i) => [id, i + 1]));
        return rows.map((r) => ({ ...r, sort: pos.get(r.id) ?? r.sort }))
          .sort((a, b) => (a.sort ?? 0) - (b.sort ?? 0));
      });
    },
    onSettled: invalidate,
  });

  const balanceOf = (id?: string | null) =>
    id ? accounts.data?.find((a) => a.id === id)?.balance ?? 0 : null;
  const currentOf = (g: GoalRow) => balanceOf(g.accountId) ?? g.currentMinor ?? 0;
  const accountName = (id?: string | null) => (id ? accounts.data?.find((a) => a.id === id)?.name : undefined);

  const blocks = useMemo(() => {
    const b: Record<Block, GoalRow[]> = { active: [], overdue: [], done: [], archive: [] };
    for (const g of list.data ?? []) {
      const cur = g.accountId ? accounts.data?.find((a) => a.id === g.accountId)?.balance ?? 0 : g.currentMinor ?? 0;
      const d = daysLeft(g.deadline);
      const kind: Block = g.archived === 1 ? "archive"
        : g.targetMinor > 0 && cur >= g.targetMinor ? "done"
        : d != null && d < 0 ? "overdue" : "active";
      b[kind].push(g);
    }
    return b;
  }, [list.data, accounts.data]);

  const onDragEnd = (block: Block) => (e: DragEndEvent) => {
    const { active, over } = e;
    if (!over || active.id === over.id) return;
    const ids = blocks[block].map((g) => g.id);
    const next = arrayMove(ids, ids.indexOf(String(active.id)), ids.indexOf(String(over.id)));
    const rest = BLOCKS.filter((x) => x !== block).flatMap((x) => blocks[x].map((g) => g.id));
    reorder.mutate([...next, ...rest]);
  };

  const open = (g?: GoalRow) => {
    setEditing(g ?? { currency: "BYN", color: "#059669", currentMinor: 0 });
    setTargetStr(g ? (g.targetMinor / 100).toString() : "");
    setCurrentStr(g ? (g.currentMinor / 100).toString() : "");
  };
  const submit = () => {
    if (!editing?.name?.trim()) return;
    void save.mutateAsync({ ...editing, targetMinor: parseMinor(targetStr) ?? 0, currentMinor: parseMinor(currentStr) ?? 0 });
  };
  const archive = (g: GoalRow) =>
    setArchived.mutate({ id: g.id, archived: 1 }, {
      onSuccess: () => toast(t("ui.goalsPage.archivedToast", { name: g.name }), {
        actionLabel: t("ui.undo"),
        onAction: () => setArchived.mutate({ id: g.id, archived: 0 }),
      }),
    });

  const renderBlock = (block: Block, title: string, opts?: { defaultOpen?: boolean; tone?: string }) => {
    const items = blocks[block];
    if (items.length === 0) return null;
    const grid = (
      <div className="grid gap-3 p-1 @2xl:grid-cols-2">
        {items.map((g) => (
          <GoalCard key={g.id} g={g} block={block} current={currentOf(g)} accountName={accountName(g.accountId)}
            onOpen={() => open(g)} onDeposit={() => setDepositing(g)} onArchive={() => archive(g)}
            onRestore={() => setArchived.mutate({ id: g.id, archived: 0 })} onDelete={() => setDeleting(g)} />
        ))}
      </div>
    );
    return (
      <Section key={block} title={title} count={items.length} {...opts}>
        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd(block)}>
          <SortableContext items={items.map((g) => g.id)} strategy={rectSortingStrategy}>{grid}</SortableContext>
        </DndContext>
      </Section>
    );
  };

  return (
    <div className="animate-fade-up mx-auto w-full max-w-4xl space-y-5">
      <div className="flex items-center justify-between">
        <h2 className="font-display text-2xl font-semibold tracking-tight">{t("nav.goals")}</h2>
        <div className="flex items-center gap-2">
          <RefreshButton />
          <Button onClick={() => open()}>+ {t("ui.add")}</Button>
        </div>
      </div>

      <div className="@container space-y-5">
        {renderBlock("active", t("ui.goalsPage.inProgress"))}
        {renderBlock("overdue", t("ui.goalsPage.overdue"), { tone: "text-destructive hover:text-destructive" })}
        {renderBlock("done", t("ui.goalsPage.done"))}
        {renderBlock("archive", t("ui.goalsPage.archive"), { defaultOpen: false })}
        {list.data?.length === 0 && <p className="text-sm text-muted-foreground">{t("ui.empty")}</p>}
      </div>

      <Dialog open={!!editing} onClose={() => setEditing(null)} closeLabel={t("ui.close")} size="lg"
        title={editing?.id ? t("ui.goalsPage.editTitle") : t("ui.goalsPage.newTitle")}>
        {editing && (
          <div className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={t("ui.name")}>
                <Input value={editing.name ?? ""} onChange={(e) => setEditing({ ...editing, name: e.target.value })} autoFocus />
              </Field>
              <Field label={t("ui.deadline")}>
                <Input type="date"
                  value={editing.deadline ?? ""} onChange={(e) => setEditing({ ...editing, deadline: e.target.value || null })} />
              </Field>
              <Field label={t("ui.goalTarget")}>
                <Input inputMode="decimal" value={targetStr} onChange={(e) => setTargetStr(e.target.value)} />
              </Field>
              {editing.accountId ? (
                <div className="flex items-center rounded border border-border bg-muted/40 px-3 py-2 text-sm text-muted-foreground">
                  {t("ui.goalCurrent")}: {formatMinor(balanceOf(editing.accountId) ?? 0, editing.currency)}
                </div>
              ) : (
                <Field label={t("ui.goalCurrent")}>
                  <Input inputMode="decimal" value={currentStr} onChange={(e) => setCurrentStr(e.target.value)} />
                </Field>
              )}
              <Field label={t("ui.currency")}>
                <RichSelect
                  value={editing.currency ?? "BYN"} onChange={(v) => setEditing({ ...editing, currency: v })}
                  disabled={!!editing.accountId}
                  items={["BYN", "USD", "EUR", "RUB"].map((c) => ({ value: c, label: c }))} />
              </Field>
              <Field label={t("ui.account")}>
                <RichSelect
                  placeholder={t("ui.goalAccountNone")}
                  value={editing.accountId ?? ""}
                  onChange={(v) => {
                    const acc = (accounts.data ?? []).find((a) => a.id === v);
                    setEditing({
                      ...editing,
                      accountId: v || null,
                      currency: acc?.currency ?? editing.currency,
                    });
                  }}
                  items={[
                    { value: "", label: t("ui.goalAccountNone") },
                    ...(accounts.data ?? []).filter((a) => !a.archived).map((a) => ({
                      value: a.id, label: `${a.name} (${a.currency})`, dot: a.color,
                    })),
                  ]} />
              </Field>
              <div>
                <div className="mb-2 text-xs font-medium text-muted-foreground">{t("ui.color")}</div>
                <ColorSwatches value={editing.color} onChange={(c) => setEditing({ ...editing, color: c })} />
              </div>
            </div>
            {editing.accountId && <p className="text-xs text-muted-foreground">{t("ui.goalAccountHint")}</p>}
            <div className="flex gap-2">
              <Button size="sm" onClick={submit} disabled={save.isPending}>{t("ui.save")}</Button>
              <Button size="sm" variant="outline" onClick={() => setEditing(null)}>{t("ui.cancel")}</Button>
            </div>
          </div>
        )}
      </Dialog>

      <Dialog open={!!depositing} onClose={() => setDepositing(null)} closeLabel={t("ui.close")} size="lg"
        title={t("ui.goalsPage.depositTitle")}>
        {depositing && (
          <TxForm
            initial={{ kind: "transfer", toAccountId: depositing.accountId ?? undefined, comment: depositing.name }}
            onDone={() => { setDepositing(null); invalidate(); }}
          />
        )}
      </Dialog>

      <Dialog open={!!deleting} onClose={() => setDeleting(null)} closeLabel={t("ui.close")}
        title={t("ui.goalsPage.deleteTitle")}>
        {deleting && (
          <div className="space-y-4">
            <p className="text-sm text-muted-foreground">{t("ui.goalsPage.deleteText", { name: deleting.name })}</p>
            <div className="flex gap-2">
              <Button size="sm" className="bg-destructive text-white hover:bg-destructive/90" disabled={del.isPending}
                onClick={() => del.mutate(deleting.id)}>{t("ui.goalsPage.deleteForever")}</Button>
              <Button size="sm" variant="outline" onClick={() => setDeleting(null)}>{t("ui.cancel")}</Button>
            </div>
          </div>
        )}
      </Dialog>
    </div>
  );
}
