import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { qk } from "@/lib/queryKeys";
import { useAccounts, useCategories, useUsers } from "@/lib/queries";
import { formatMinor } from "@/lib/money";
import {
  conflictRow, diffFields, moneyCurrency,
  isMoneyField, isDateField, isBoolField,
  type ConflictRow, type ConflictItem,
} from "@/lib/conflictDiff";
import { Button } from "@/components/ui/button";

/** One conflict (or a duplicate group) as a field-by-field comparison of the
 * two versions, with resolve buttons. Shared by the settings section and the
 * global popup so both tell the same story. */
export function ConflictCard({
  group,
  onResolve,
  resolving,
}: {
  group: ConflictItem[];
  onResolve: (winner: "local" | "server") => void;
  resolving?: boolean;
}) {
  const { t } = useTranslation();
  const accounts = useAccounts();
  const categories = useCategories();
  const users = useUsers();
  // "Host" means nothing to a cloud user — name the other side properly.
  const syncStatus = useQuery({ queryKey: qk.syncStatus, queryFn: api.syncStatus, staleTime: 30_000 });
  const cloud = (syncStatus.data as { kind?: string } | undefined)?.kind === "cloud";
  const variantBKey = cloud ? "ui.variantBCloud" : "ui.variantB";
  const keepBKey = cloud ? "ui.keepBCloud" : "ui.keepB";
  const c = group[0];
  const local = conflictRow(c.local) ?? {};
  const server = conflictRow(c.server) ?? {};
  const fields = diffFields(local, server);

  const accRow = (id: unknown): { name?: string; currency?: string } | undefined =>
    (accounts.data as Array<{ id: string; name?: string; currency?: string }> | undefined)?.find(
      (a) => a.id === id,
    );
  const accCurrency = (id: unknown) => accRow(id)?.currency;
  const accName = (id: unknown) => accRow(id)?.name ?? (typeof id === "string" ? id.slice(0, 8) : "—");
  const catName = (id: unknown) => {
    const row = (categories.data as Array<{ id: string; name: string; key?: string }> | undefined)?.find(
      (x) => x.id === id,
    );
    if (!row) return typeof id === "string" ? id.slice(0, 8) : "—";
    return row.key ? t(`categories.${row.key}`, row.name) : row.name;
  };
  const userName = (id: unknown) => {
    const row = (users.data as Array<{ id: string; name: string }> | undefined)?.find((u) => u.id === id);
    return row?.name ?? (typeof id === "string" ? id.slice(0, 8) : "—");
  };

  const fmt = (field: string, v: unknown, row: ConflictRow): ReactNode => {
    if (v == null || v === "") return "—";
    if (isMoneyField(field) && typeof v === "number") {
      return formatMinor(v, moneyCurrency(field, row, accCurrency));
    }
    if (isDateField(field)) return String(v).replace("T", " ").slice(0, 16);
    if (isBoolField(field)) return Number(v) ? t("ui.yes") : t("ui.no");
    if (field === "accountId" || field === "toAccountId") return accName(v);
    if (field === "categoryId") return catName(v);
    if (field === "spentByUserId" || field === "createdByUserId" || field === "userId" || field === "ownerUserId") {
      return userName(v);
    }
    if (field === "kind" && (row as ConflictRow).amountMinor !== undefined) {
      return t(`ui.txKind.${String(v)}`, String(v));
    }
    return String(v);
  };

  /** Context line so the user can tell *which* record is fighting, not just
   * how the versions differ. */
  const headline = (): string => {
    const v = Object.keys(server).length ? server : local;
    if (c.entity === "transactions") {
      const day = String(v.occurredAt ?? "").slice(0, 10);
      const kind = t(`ui.txKind.${String(v.kind ?? "expense")}`, String(v.kind ?? ""));
      const bits = [kind, day, v.categoryId ? catName(v.categoryId) : "", accName(v.accountId)];
      const head = bits.filter(Boolean).join(" · ");
      const comment = typeof v.comment === "string" && v.comment ? ` — ${v.comment}` : "";
      return head + comment;
    }
    if (typeof v.name === "string" && v.name) return v.name;
    return "";
  };

  return (
    <div className="space-y-2 rounded-xl border border-destructive/40 bg-card p-3">
      <div className="text-xs text-muted-foreground">
        {t(`ui.entity.${c.entity}`, { defaultValue: c.entity })}
        {headline() && <span className="text-foreground"> · {headline()}</span>}
        {group.length > 1 && ` ×${group.length}`} · {t("ui.conflictHint")}
      </div>
      {fields.length > 0 ? (
        <div className="overflow-hidden rounded-lg border border-border">
          <table className="w-full text-sm">
            <thead>
              <tr className="bg-muted/50 text-xs text-muted-foreground">
                <th className="px-2 py-1 text-left font-medium"></th>
                <th className="px-2 py-1 text-left font-medium">{t("ui.variantA")}</th>
                <th className="px-2 py-1 text-left font-medium">{t(variantBKey)}</th>
              </tr>
            </thead>
            <tbody>
              {fields.map((f) => (
                <tr key={f} className="border-t border-border">
                  <td className="px-2 py-1 text-xs text-muted-foreground">
                    {t(`ui.field.${f}`, { defaultValue: f })}
                  </td>
                  <td className="px-2 py-1">{fmt(f, local[f], local)}</td>
                  <td className="px-2 py-1">{fmt(f, server[f], server)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <p className="text-xs text-muted-foreground">{t("ui.conflictNoDiff")}</p>
      )}
      <div className="flex gap-2">
        <Button size="sm" className="flex-1" disabled={resolving} onClick={() => onResolve("local")}>
          {t("ui.keepA")}
        </Button>
        <Button size="sm" variant="outline" className="flex-1" disabled={resolving} onClick={() => onResolve("server")}>
          {t(keepBKey)}
        </Button>
      </div>
    </div>
  );
}
