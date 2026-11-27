import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Paperclip, Star, X } from "lucide-react";
import { api } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { RichSelect } from "@/components/ui/rich-select";
import { Segmented } from "@/components/ui/segmented";
import { CategoryIcon } from "@/components/ui/category-icon";
import { dayLabel, formatMinor, isoOf, nowLocalIso, parseMinor, todayIso } from "@/lib/money";
import { nextRateSource } from "@/lib/fx";
import { ownerLabelKey } from "@/lib/owners";
import { invalidateMoney, qk } from "@/lib/queryKeys";
import { useAccounts, useCategories, useSettings, useUsers } from "@/lib/queries";
import { TEMPLATES_KEY, addTemplate, parseTemplates, removeTemplate, type TxTemplate } from "@/lib/txTemplates";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast";
import { FxHint } from "@/components/transactions/FxHint";
import { TxAttachments } from "@/components/attachments/TxAttachments";
import type { AccountRow, CategoryRow, FxSuggestReq, RateKind, TransactionRow } from "@/lib/types";

const ENTRY_CURRENCIES = ["BYN", "USD", "EUR", "RUB"];
/** Receipt photos are capped so a huge file can't stall the app. */
const MAX_PHOTO_MB = 15;
const MAX_PHOTO_BYTES = MAX_PHOTO_MB * 1024 * 1024;
/** Up to this many accounts are one-click chips; more fall back to a dropdown. */
const CHIP_ACCOUNTS = 6;
/** Most-used categories offered as chips, counted over this many days. */
const TOP_CATS = 5;
const TOP_CATS_DAYS = 90;

type Kind = TransactionRow["kind"];
type Draft = Partial<TransactionRow>;
type Missing = "amount" | "account" | "toAccount" | "toAmount" | "category";

const plain = (minor: number | null | undefined) => (minor ? formatMinor(minor).replace(/[\u00A0\u202F]/g, "") : "");

/** One-click pill for accounts and categories. */
function Chip({ selected, onClick, invalid, children }: {
  selected: boolean; onClick: () => void; invalid?: boolean; children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={cn(
        "inline-flex h-9 max-w-full cursor-pointer items-center gap-1.5 rounded-full border px-3 text-sm transition-colors",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background",
        selected
          ? "border-primary bg-primary/10 font-medium text-foreground"
          : cn("border-border text-muted-foreground hover:bg-muted hover:text-foreground", invalid && "border-destructive"),
      )}
    >
      {children}
    </button>
  );
}

/** Accounts as chips (few) or a dropdown (many). */
function AccountPicker({ id, value, onChange, accounts, invalid, placeholder }: {
  id: string; value: string; onChange: (id: string) => void; accounts: AccountRow[]; invalid?: boolean; placeholder: string;
}) {
  if (accounts.length <= CHIP_ACCOUNTS) {
    return (
      <div id={id} role="group" aria-label={placeholder} className="flex flex-wrap gap-2">
        {accounts.map((a) => (
          <Chip key={a.id} selected={value === a.id} onClick={() => onChange(a.id)} invalid={invalid}>
            <span className="h-2.5 w-2.5 shrink-0 rounded-full" style={{ background: a.color ?? "#9ca3af" }} />
            <span className="truncate">{a.name}{a.last4 ? ` ·${a.last4}` : ""}</span>
            <span className="text-xs text-muted-foreground">{a.currency}</span>
          </Chip>
        ))}
      </div>
    );
  }
  return (
    <RichSelect id={id} invalid={invalid} placeholder={placeholder} value={value} onChange={onChange}
      items={[
        { value: "", label: placeholder },
        ...accounts.map((a) => ({ value: a.id, label: `${a.name}${a.last4 ? ` ·${a.last4}` : ""} (${a.currency})`, dot: a.color })),
      ]} />
  );
}

/** Transaction create/edit form. `initial` seeds the state; `onDone(saved)` fires on save or cancel. */
export function TxForm({ initial, onDone }: { initial: Draft; onDone: (saved: boolean) => void }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const isNew = !initial.id;
  const [editing, setEditing] = useState<Draft>(() => ({ occurredAt: nowLocalIso(), ...initial }));
  const [photo, setPhoto] = useState<File | null>(null);
  const [photoErr, setPhotoErr] = useState(false);
  const [accKey, setAccKey] = useState(0);
  const [toKey, setToKey] = useState(0);
  /** Bumped when a template fills the form, to remount the uncontrolled amount inputs. */
  const [formKey, setFormKey] = useState(0);
  const [tried, setTried] = useState(false);
  // Secondary fields (time, comment, photo) stay folded on a fresh entry.
  const [more, setMore] = useState(!isNew || !!initial.comment);
  // Last amount filled from the rate suggestion — typing over it marks the entry manual.
  const [filled, setFilled] = useState<{ amount: number; kind: RateKind; ctx: string } | null>(null);

  const accounts = useAccounts();
  const categories = useCategories();
  const users = useUsers();
  const settings = useSettings();
  const kind: Kind = editing.kind ?? "expense";
  const active = useMemo(() => (accounts.data ?? []).filter((a) => !a.archived), [accounts.data]);
  const accountOf = (id?: string | null) => (accounts.data ?? []).find((a) => a.id === id);

  const topCatsQ = useQuery({
    queryKey: qk.txList("top-cats", kind),
    queryFn: () => {
      const d = new Date();
      d.setDate(d.getDate() - TOP_CATS_DAYS);
      return api.transactionList<TransactionRow>({ from: isoOf(d), kind, limit: 500 });
    },
    enabled: kind !== "transfer",
    staleTime: 5 * 60_000,
  });

  const templates = parseTemplates(settings.data?.[TEMPLATES_KEY]);
  const saveTemplates = useMutation({
    mutationFn: (list: TxTemplate[]) => api.setSetting(TEMPLATES_KEY, JSON.stringify(list)),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.settings }),
  });

  const invalidate = () => invalidateMoney(qc);
  const save = useMutation({
    mutationFn: async (x: Record<string, unknown>) => {
      const row = await api.transactionUpsert<TransactionRow>(x);
      if (photo) {
        const bytes = new Uint8Array(await photo.arrayBuffer());
        await api.attachmentAdd(row.id, photo.name, photo.type || "image/jpeg", bytes);
      }
      return row;
    },
    onSuccess: () => { invalidate(); onDone(true); },
  });

  const catName = (c?: CategoryRow) => (c ? (c.key ? t(`categories.${c.key}`, c.name) : c.name) : "—");
  const cats = (categories.data ?? []).filter((c) => c.kind === kind && !c.archived);
  const topCats = (() => {
    const n = new Map<string, number>();
    for (const x of topCatsQ.data ?? []) if (x.categoryId) n.set(x.categoryId, (n.get(x.categoryId) ?? 0) + 1);
    return [...n.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([id]) => cats.find((c) => c.id === id))
      .filter((c): c is CategoryRow => !!c)
      .slice(0, TOP_CATS);
  })();
  // Every entry carries an owner: on edit it is the saved (or author) user, on
  // create it defaults to this device's current user.
  const spenderId = editing.spentByUserId ?? editing.createdByUserId ?? settings.data?.["current_user_id"] ?? "";
  const spenderLabel = t(ownerLabelKey(kind));
  const accCurrency = accountOf(editing.accountId)?.currency;
  /** The amount field holds a currency other than the account's (kept in origAmountMinor).
   *  Works before an account is picked too: a chosen currency is never reset by the account. */
  const entryIsOrig = kind !== "transfer" && !!editing.origCurrency && editing.origCurrency !== accCurrency;
  const foreign = entryIsOrig && !!accCurrency;
  const entryCurrencies = [...new Set([accCurrency, ...ENTRY_CURRENCIES].filter(Boolean) as string[])];
  const shownCurrency = entryIsOrig ? editing.origCurrency ?? "" : accCurrency ?? "";
  const setCurrency = (cur: string) => {
    if (cur === accCurrency) {
      setEditing({ ...editing, origCurrency: null, origAmountMinor: null, rateSource: null,
        amountMinor: entryIsOrig ? editing.origAmountMinor ?? 0 : editing.amountMinor });
    } else {
      setEditing({ ...editing, origCurrency: cur, rateSource: null,
        origAmountMinor: entryIsOrig ? editing.origAmountMinor : editing.amountMinor, amountMinor: 0 });
    }
  };
  /** Switches account; a currency picked by hand stays, and collapses into a
   *  plain amount only when the new account is in that very currency. */
  const pickAccount = (id: string) => {
    const cur = accountOf(id)?.currency;
    if (kind === "transfer" || !editing.origCurrency) setEditing({ ...editing, accountId: id });
    else if (editing.origCurrency === cur) {
      setEditing({ ...editing, accountId: id, amountMinor: editing.origAmountMinor ?? editing.amountMinor,
        origCurrency: null, origAmountMinor: null, rateSource: null });
    } else setEditing({ ...editing, accountId: id, amountMinor: 0, rateSource: null });
  };
  const toAccCurrency = accountOf(editing.toAccountId)?.currency;
  // A cross-currency transfer needs the credited amount in the destination currency.
  const crossCurrency = kind === "transfer" && !!toAccCurrency && !!accCurrency && toAccCurrency !== accCurrency;
  const opDate = (editing.occurredAt ?? "").slice(0, 10) || todayIso();

  const occurredAt = editing.occurredAt ?? "";
  const fxReq: FxSuggestReq | null =
    foreign && editing.accountId && editing.origCurrency
      ? { kind, accountId: editing.accountId, enteredCurrency: editing.origCurrency,
          amountMinor: editing.origAmountMinor ?? 0, occurredAt }
      : crossCurrency && editing.accountId && editing.toAccountId
        ? { kind: "transfer", accountId: editing.accountId, toAccountId: editing.toAccountId,
            amountMinor: editing.amountMinor ?? 0, occurredAt }
        : null;
  // Which field/accounts/currency a filled amount belongs to — a fill is only
  // remembered while that context is unchanged.
  const fxCtx = (field: string) =>
    [field, kind, editing.accountId, editing.toAccountId, editing.origCurrency].join("|");
  const filledFor = (field: string) => (filled && filled.ctx === fxCtx(field) ? filled : null);
  const fill = (field: "amountMinor" | "toAmountMinor") => (amount: number, rk: RateKind) => {
    setFilled({ amount, kind: rk, ctx: fxCtx(field) });
    setEditing({ ...editing, [field]: amount, rateSource: rk });
    if (field === "amountMinor") setAccKey((k) => k + 1);
    else setToKey((k) => k + 1);
  };

  // The amount the backend would persist (same rule as submit()).
  const effectiveAmount = foreign
    ? editing.amountMinor
    : editing.origCurrency
      ? editing.origAmountMinor ?? editing.amountMinor
      : editing.amountMinor;
  const missing = new Set<Missing>();
  if (!(effectiveAmount != null && effectiveAmount > 0)) missing.add("amount");
  if (!editing.accountId) missing.add("account");
  if (kind === "transfer") {
    if (!editing.toAccountId || editing.toAccountId === editing.accountId) missing.add("toAccount");
    if (crossCurrency && !(editing.toAmountMinor != null && editing.toAmountMinor > 0)) missing.add("toAmount");
  } else if (!editing.categoryId) {
    missing.add("category");
  }
  // Operations may not be dated after today (calendar day); time is free.
  const futureDate = opDate > todayIso();
  const show = tried && (missing.size > 0 || futureDate);
  const firstMissing: Missing | undefined = show && !futureDate ? (["amount", "account", "category", "toAccount", "toAmount"] as const).find((k) => missing.has(k)) : undefined;

  const backendErr = (e: unknown): string => {
    const m = String(e instanceof Error ? e.message : e);
    if (/future/i.test(m)) return t("ui.err.futureDate");
    if (/same account/i.test(m)) return t("ui.err.sameAccount");
    if (/category/i.test(m)) return t("ui.err.category");
    if (/account/i.test(m)) return t("ui.err.account");
    if (/amount|original/i.test(m)) return t("ui.err.amount");
    if (/attachment|photo/i.test(m)) return t("ui.err.photoSize", { mb: MAX_PHOTO_MB });
    return t("ui.err.generic");
  };

  const submit = () => {
    setTried(true);
    if (missing.size > 0 || futureDate) return;
    const amount = effectiveAmount;
    void save.mutateAsync({
      ...editing,
      kind,
      occurredAt: editing.occurredAt ?? nowLocalIso(),
      amountMinor: typeof amount === "number" ? amount : 0,
      origCurrency: foreign ? editing.origCurrency : null,
      origAmountMinor: foreign ? editing.origAmountMinor : null,
      toAmountMinor: crossCurrency ? (editing.toAmountMinor ?? null) : null,
      rateSource: foreign || crossCurrency ? (editing.rateSource ?? null) : null,
      spentByUserId: spenderId || null,
    });
  };

  const setKind = (k: Kind) => {
    // Transfers have no entered currency: keep the typed figure as the plain amount.
    const fold = k === "transfer" && entryIsOrig
      ? { amountMinor: editing.origAmountMinor ?? 0, origCurrency: null, origAmountMinor: null, rateSource: null }
      : {};
    setEditing({ ...editing, ...fold, kind: k, categoryId: null });
    if (fold.amountMinor !== undefined) setFormKey((n) => n + 1);
  };

  // ---- templates ----
  const templateName = () =>
    editing.comment?.trim()
    || (kind === "transfer"
      ? `${accountOf(editing.accountId)?.name ?? ""} → ${accountOf(editing.toAccountId)?.name ?? ""}`
      : catName(cats.find((c) => c.id === editing.categoryId)));
  const canTemplate = !!editing.accountId && (kind === "transfer" ? !!editing.toAccountId : !!editing.categoryId);
  const saveAsTemplate = () => {
    if (!canTemplate || !editing.accountId) return;
    const tpl: TxTemplate = {
      id: crypto.randomUUID(),
      name: templateName().slice(0, 40),
      kind,
      accountId: editing.accountId,
      toAccountId: kind === "transfer" ? editing.toAccountId : null,
      categoryId: kind === "transfer" ? null : editing.categoryId,
      spentByUserId: spenderId || null,
      amountMinor: entryIsOrig ? null : editing.amountMinor || null,
      origCurrency: entryIsOrig ? editing.origCurrency : null,
      origAmountMinor: entryIsOrig ? editing.origAmountMinor || null : null,
      comment: editing.comment?.trim() || "",
    };
    saveTemplates.mutate(addTemplate(templates, tpl), { onSuccess: () => toast(t("ui.tpl.saved", { name: tpl.name })) });
  };
  const applyTemplate = (tpl: TxTemplate) => {
    const acc = accountOf(tpl.accountId);
    setEditing({
      ...editing,
      kind: tpl.kind,
      accountId: acc && !acc.archived ? tpl.accountId : editing.accountId,
      toAccountId: tpl.toAccountId ?? null,
      categoryId: tpl.categoryId ?? null,
      spentByUserId: tpl.spentByUserId ?? editing.spentByUserId,
      amountMinor: tpl.amountMinor ?? 0,
      origCurrency: tpl.origCurrency ?? null,
      origAmountMinor: tpl.origAmountMinor ?? null,
      toAmountMinor: null,
      rateSource: null,
      comment: tpl.comment ?? "",
    });
    if (tpl.comment) setMore(true);
    setFilled(null);
    setTried(false);
    setFormKey((n) => n + 1);
  };
  const deleteTemplate = (tpl: TxTemplate) => {
    const before = templates;
    saveTemplates.mutate(removeTemplate(templates, tpl.id), {
      onSuccess: () => toast(t("ui.tpl.deleted", { name: tpl.name }), {
        actionLabel: t("ui.undo"),
        onAction: () => saveTemplates.mutate(before),
      }),
    });
  };

  // ---- summary line ----
  const amountText = (() => {
    if (entryIsOrig) {
      if (!editing.origAmountMinor) return "";
      const conv = foreign && editing.amountMinor ? ` (${formatMinor(editing.amountMinor, accCurrency)})` : "";
      return `${formatMinor(editing.origAmountMinor, editing.origCurrency ?? "")}${conv}`;
    }
    return editing.amountMinor ? formatMinor(editing.amountMinor, accCurrency ?? "") : "";
  })();
  const sign = kind === "expense" ? "−" : kind === "income" ? "+" : "";
  const ownerName = (users.data ?? []).find((u) => u.id === spenderId)?.name;
  const summary = [
    amountText && `${sign}${amountText}`,
    kind === "transfer"
      ? [accountOf(editing.accountId)?.name, accountOf(editing.toAccountId)?.name].filter(Boolean).join(" → ")
      : accountOf(editing.accountId)?.name,
    kind !== "transfer" && editing.categoryId ? catName(cats.find((c) => c.id === editing.categoryId)) : "",
    ownerName,
    dayLabel(opDate, t),
  ].filter(Boolean);

  const fewUsers = (users.data ?? []).length > 0 && (users.data ?? []).length <= 4;
  const amountTone = kind === "expense" ? "text-expense" : kind === "income" ? "text-income" : "";

  return (
    <form
      className="space-y-4 rounded-2xl border border-primary/40 bg-card p-4"
      onSubmit={(e) => { e.preventDefault(); submit(); }}
      onKeyDown={(e) => { if (e.key === "Escape") { e.preventDefault(); onDone(false); } }}
    >
      {isNew && templates.length > 0 && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs font-medium text-muted-foreground">{t("ui.tpl.title")}</span>
          {templates.map((tpl) => (
            <span key={tpl.id} className="group inline-flex h-8 items-center rounded-full border border-border bg-muted/40 text-sm transition-colors hover:bg-muted">
              <button type="button" className="h-full cursor-pointer truncate rounded-l-full pl-3 pr-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                onClick={() => applyTemplate(tpl)} title={t("ui.tpl.apply")}>
                {tpl.name}
              </button>
              <button type="button" aria-label={t("ui.tpl.delete", { name: tpl.name })} title={t("ui.tpl.delete", { name: tpl.name })}
                className="flex h-full w-7 cursor-pointer items-center justify-center rounded-r-full text-muted-foreground hover:text-destructive focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                onClick={() => deleteTemplate(tpl)}>
                <X className="h-3.5 w-3.5" />
              </button>
            </span>
          ))}
        </div>
      )}

      <Segmented<Kind> value={kind} onChange={setKind} className="w-fit"
        options={(["expense", "income", "transfer"] as const).map((k) => ({ value: k, label: t(`ui.txKind.${k}`) }))} />

      <Field label={t("ui.amount")} htmlFor="tx-amount">
        <div className="flex flex-wrap items-center gap-2">
          <Input key={`amt-${entryIsOrig}-${editing.origCurrency ?? ""}-${formKey}`} id="tx-amount"
            autoFocus={isNew}
            className={cn("h-12 min-w-0 flex-1 basis-48 text-xl font-semibold", amountTone)}
            invalid={show && missing.has("amount")}
            placeholder="0,00" inputMode="decimal" autoComplete="off"
            defaultValue={plain(entryIsOrig ? editing.origAmountMinor : editing.amountMinor)}
            onChange={(e) => {
              const v = parseMinor(e.target.value) ?? 0;
              setEditing(entryIsOrig ? { ...editing, origAmountMinor: v } : { ...editing, amountMinor: v });
            }} />
          {kind !== "transfer" && (
            <Segmented value={shownCurrency} onChange={setCurrency} className="shrink-0"
              options={entryCurrencies.map((c) => ({ value: c, label: c }))} />
          )}
        </div>
      </Field>

      <Field label={kind === "transfer" ? t("ui.fromAccount") : t("ui.account")} htmlFor="tx-account">
        <AccountPicker id="tx-account" value={editing.accountId ?? ""} accounts={active} placeholder={t("ui.account")}
          invalid={show && missing.has("account")} onChange={pickAccount} />
      </Field>

      {foreign && (
        <Field label={`${t("ui.accountAmount")} (${accCurrency})`} htmlFor="tx-acc-amount">
          <div className="flex flex-wrap items-center gap-2">
            <Input key={`acc-${editing.origCurrency}-${accKey}-${formKey}`} id="tx-acc-amount" className="w-36"
              invalid={show && missing.has("amount")}
              inputMode="decimal" placeholder="0,00"
              defaultValue={plain(editing.amountMinor)}
              onChange={(e) => {
                const v = parseMinor(e.target.value) ?? 0;
                setEditing({ ...editing, amountMinor: v, rateSource: nextRateSource(filledFor("amountMinor"), v) });
              }} />
            <FxHint req={fxReq} knownCurrency={editing.origCurrency ?? ""} current={editing.amountMinor || null}
              rateSource={editing.rateSource} onFill={fill("amountMinor")} />
          </div>
        </Field>
      )}

      {kind === "transfer" ? (
        <Field label={t("ui.toAccount")} htmlFor="tx-to-account">
          <AccountPicker id="tx-to-account" value={editing.toAccountId ?? ""} placeholder={t("ui.toAccount")}
            accounts={active.filter((a) => a.id !== editing.accountId)}
            invalid={show && missing.has("toAccount")}
            onChange={(v) => setEditing({ ...editing, toAccountId: v })} />
        </Field>
      ) : (
        <Field label={t("ui.category")} htmlFor="tx-category">
          <div className="space-y-2">
            {topCats.length > 0 && (
              <div className="flex flex-wrap gap-2">
                {topCats.map((c) => (
                  <Chip key={c.id} selected={editing.categoryId === c.id} onClick={() => setEditing({ ...editing, categoryId: c.id })}>
                    <CategoryIcon icon={c.icon} color={c.color} size={20} />
                    <span className="truncate">{catName(c)}</span>
                  </Chip>
                ))}
              </div>
            )}
            <RichSelect id="tx-category" invalid={show && missing.has("category")}
              placeholder={t("ui.category")}
              value={editing.categoryId ?? ""} onChange={(v) => setEditing({ ...editing, categoryId: v })}
              items={[
                { value: "", label: t("ui.category") },
                ...cats.map((c) => ({
                  value: c.id, label: catName(c),
                  icon: <CategoryIcon icon={c.icon} color={c.color} size={20} />,
                })),
              ]} />
          </div>
        </Field>
      )}

      {crossCurrency && (
        <Field label={`${t("ui.field.toAmountMinor")} (${toAccCurrency})`} htmlFor="tx-to-amount">
          <div className="flex flex-wrap items-center gap-2">
            <Input key={`to-${accCurrency}-${toAccCurrency}-${toKey}-${formKey}`} id="tx-to-amount" className="w-36"
              invalid={show && missing.has("toAmount")}
              inputMode="decimal" placeholder="0,00"
              defaultValue={plain(editing.toAmountMinor)}
              onChange={(e) => {
                const v = parseMinor(e.target.value) ?? null;
                setEditing({ ...editing, toAmountMinor: v, rateSource: nextRateSource(filledFor("toAmountMinor"), v) });
              }} />
            <FxHint req={fxReq} knownCurrency={accCurrency ?? ""} current={editing.toAmountMinor ?? null}
              rateSource={editing.rateSource} onFill={fill("toAmountMinor")} />
          </div>
        </Field>
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t("ui.date")} htmlFor="tx-date">
          <Input id="tx-date" type="date" value={opDate} max={todayIso()}
            invalid={show && futureDate}
            onChange={(e) => e.target.value && setEditing({ ...editing,
              occurredAt: `${e.target.value}T${editing.occurredAt?.slice(11, 19) || nowLocalIso().slice(11)}` })} />
        </Field>
        <Field label={spenderLabel} htmlFor="tx-spent-by">
          {fewUsers ? (
            <Segmented value={spenderId} onChange={(v) => setEditing({ ...editing, spentByUserId: v })} className="w-fit"
              options={(users.data ?? []).map((u) => ({
                value: u.id,
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <span className="h-2 w-2 rounded-full" style={{ background: u.color ?? "#9ca3af" }} />
                    {u.name}
                  </span>
                ),
              }))} />
          ) : (
            <RichSelect id="tx-spent-by" value={spenderId}
              onChange={(v) => setEditing({ ...editing, spentByUserId: v })}
              items={(users.data ?? []).map((u) => ({ value: u.id, label: u.name, dot: u.color }))} />
          )}
        </Field>
      </div>

      <div>
        <button type="button" aria-expanded={more} onClick={() => setMore((v) => !v)}
          className="inline-flex min-h-9 cursor-pointer items-center gap-1.5 rounded-lg text-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <ChevronDown className={cn("h-4 w-4 transition-transform", more && "rotate-180")} />
          {t("ui.moreFields")}
        </button>
        {more && (
          <div className="mt-2 space-y-4">
            <div className="grid gap-4 sm:grid-cols-[8rem_1fr]">
              <Field label={t("ui.time")} htmlFor="tx-time">
                <Input id="tx-time" type="time" value={editing.occurredAt?.slice(11, 16) ?? ""}
                  onChange={(e) => setEditing({ ...editing, occurredAt: `${opDate}T${e.target.value || "00:00"}:00` })} />
              </Field>
              <Field label={t("ui.comment")} htmlFor="tx-comment">
                <Input id="tx-comment" value={editing.comment ?? ""}
                  onChange={(e) => setEditing({ ...editing, comment: e.target.value })} />
              </Field>
            </div>
            <label className="flex min-h-9 w-fit cursor-pointer items-center gap-2 text-sm text-muted-foreground transition-colors hover:text-foreground">
              <input type="file" accept="image/*" className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0] ?? null;
                  if (f && f.size > MAX_PHOTO_BYTES) {
                    setPhoto(null);
                    setPhotoErr(true);
                  } else {
                    setPhoto(f);
                    setPhotoErr(false);
                  }
                }} />
              <Paperclip className="h-4 w-4" /> {photo ? photo.name : t("ui.photo")}
              {photoErr && <span className="text-destructive">{t("ui.err.photoSize", { mb: MAX_PHOTO_MB })}</span>}
            </label>
            {editing.id && <TxAttachments txId={editing.id} editable />}
          </div>
        )}
      </div>

      {(amountText || editing.accountId) && (
        <div className="rounded-xl bg-muted/50 px-3 py-2 text-sm">
          <span className={cn("font-semibold", amountText && amountTone)}>{summary[0]}</span>
          {summary.length > 1 && <span className="text-muted-foreground"> · {summary.slice(1).join(" · ")}</span>}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" type="submit" loading={save.isPending}>{t("ui.save")}</Button>
        <Button size="sm" type="button" variant="outline" onClick={() => onDone(false)}>{t("ui.cancel")}</Button>
        <Button size="sm" type="button" variant="ghost" disabled={!canTemplate || saveTemplates.isPending}
          onClick={saveAsTemplate} title={t("ui.tpl.saveHint")}>
          <Star className="h-4 w-4" /> {t("ui.tpl.save")}
        </Button>
        {show && futureDate && <span className="text-sm text-destructive">{t("ui.err.futureDate")}</span>}
        {firstMissing && (
          <span className="text-sm text-destructive">
            {t(`ui.err.${firstMissing === "toAccount" && editing.toAccountId === editing.accountId && editing.accountId ? "sameAccount" : firstMissing}`)}
          </span>
        )}
        {save.isError && <span className="text-sm text-destructive">{backendErr(save.error)}</span>}
      </div>
    </form>
  );
}
