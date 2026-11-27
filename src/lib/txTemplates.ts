import type { TransactionRow } from "@/lib/types";

/** Local setting holding the JSON list of operation templates (per device). */
export const TEMPLATES_KEY = "tx_templates";
export const MAX_TEMPLATES = 12;

/** A starred operation: everything but the date, re-applied in one click. */
export interface TxTemplate {
  id: string;
  name: string;
  kind: TransactionRow["kind"];
  accountId: string;
  toAccountId?: string | null;
  categoryId?: string | null;
  spentByUserId?: string | null;
  amountMinor?: number | null;
  origCurrency?: string | null;
  origAmountMinor?: number | null;
  comment?: string;
}

const KINDS = new Set(["expense", "income", "transfer"]);

/** Tolerant reader: bad JSON or malformed entries are dropped, never thrown. */
export function parseTemplates(raw: string | null | undefined): TxTemplate[] {
  if (!raw) return [];
  try {
    const v: unknown = JSON.parse(raw);
    if (!Array.isArray(v)) return [];
    return v.filter(
      (x): x is TxTemplate =>
        !!x && typeof x === "object" && typeof x.id === "string" && typeof x.name === "string"
        && typeof x.accountId === "string" && KINDS.has(x.kind),
    );
  } catch {
    return [];
  }
}

/** Adds a template; one with the same name (case-insensitive) is replaced. Newest first, capped. */
export function addTemplate(list: TxTemplate[], tpl: TxTemplate): TxTemplate[] {
  const key = tpl.name.trim().toLowerCase();
  return [tpl, ...list.filter((x) => x.name.trim().toLowerCase() !== key)].slice(0, MAX_TEMPLATES);
}

export const removeTemplate = (list: TxTemplate[], id: string) => list.filter((x) => x.id !== id);
