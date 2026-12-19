/** Pure helpers behind the conflict UI: parse the two sides of a conflict,
 * compute the fields that actually differ, and format values for display.
 * Kept free of React so the logic is unit-testable. */

export type ConflictRow = Record<string, unknown>;

/** Sync bookkeeping fields carry no user meaning in a diff. */
export const CONFLICT_META_FIELDS = new Set([
  "id", "version", "seq", "localDirty", "createdAt", "updatedAt", "updatedByDevice",
  "deviceId", "entity", "op", "payload", "tgMessageId", "source", "rateSource",
]);

/** Fields holding money in minor units. */
export const MONEY_FIELDS = new Set([
  "amountMinor", "toAmountMinor", "origAmountMinor", "targetMinor", "currentMinor", "balance",
]);

const DATE_FIELDS = new Set(["occurredAt", "deadline", "nextDue", "dueDate", "paidAt", "createdAt"]);
const BOOL_FIELDS = new Set(["active", "archived", "includeInTotal", "isSystem"]);

/** Parses one side of a conflict. The local payload is the wrapped push op
 * ({deviceId, entity, op, payload}), the server payload is the bare row. */
export function conflictRow(json: string): ConflictRow | null {
  try {
    const v = JSON.parse(json);
    if (!v || typeof v !== "object" || Array.isArray(v)) return null;
    if (v.payload && typeof v.payload === "object" && !Array.isArray(v.payload)) {
      return v.payload as ConflictRow;
    }
    return v as ConflictRow;
  } catch {
    return null;
  }
}

/** Keys on which the two rows genuinely differ, meta fields excluded. */
export function diffFields(a: ConflictRow, b: ConflictRow): string[] {
  const keys = new Set<string>();
  for (const k of Object.keys(a)) if (!CONFLICT_META_FIELDS.has(k)) keys.add(k);
  for (const k of Object.keys(b)) if (!CONFLICT_META_FIELDS.has(k)) keys.add(k);
  return [...keys]
    .filter((k) => JSON.stringify(a[k] ?? null) !== JSON.stringify(b[k] ?? null))
    .sort();
}

export function isMoneyField(field: string): boolean {
  return MONEY_FIELDS.has(field);
}
export function isDateField(field: string): boolean {
  return DATE_FIELDS.has(field);
}
export function isBoolField(field: string): boolean {
  return BOOL_FIELDS.has(field);
}

/** Currency a money field is denominated in, derived from the row itself.
 * amountMinor follows the transaction's account currency, origAmountMinor
 * the original currency; everything else falls back to the row currency. */
export function moneyCurrency(
  field: string,
  row: ConflictRow,
  accountCurrency: (accountId: unknown) => string | undefined,
): string {
  if (field === "origAmountMinor") return String(row.origCurrency ?? row.currency ?? "BYN");
  if (field === "amountMinor" || field === "balance") {
    return accountCurrency(row.accountId) ?? String(row.currency ?? "BYN");
  }
  if (field === "toAmountMinor") {
    return accountCurrency(row.toAccountId) ?? accountCurrency(row.accountId) ?? String(row.currency ?? "BYN");
  }
  return String(row.currency ?? "BYN");
}

/** One conflict row as the backend returns it. */
export interface ConflictItem {
  id: string;
  entity: string;
  entityId: string;
  local: string;
  server: string;
}

/** Groups conflict rows by the entity they fight over — thousands of stale
 * duplicates once shipped as one card each. */
export function groupConflicts(list: ConflictItem[]): [string, ConflictItem[]][] {
  const groups = new Map<string, ConflictItem[]>();
  for (const c of list) {
    const k = `${c.entity}|${c.entityId}`;
    const g = groups.get(k) ?? [];
    g.push(c);
    groups.set(k, g);
  }
  return [...groups.entries()];
}
