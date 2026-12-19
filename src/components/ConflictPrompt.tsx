import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { qk } from "@/lib/queryKeys";
import { Dialog } from "@/components/ui/dialog";
import { ConflictCard } from "@/components/ConflictCard";
import { groupConflicts, type ConflictItem } from "@/lib/conflictDiff";

/// Global modal that pops up whenever sync conflicts appear — a silent entry
/// in the settings page is too easy to miss, and an unresolved conflict means
/// the devices disagree about real data. Closing the dialog snoozes the
/// current set for the session; any *new* conflict reopens it.
export function ConflictPrompt() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const list = useQuery({ queryKey: qk.conflicts, queryFn: api.conflictList, refetchInterval: 15000 });
  // Ids the user snoozed this session; conflict ids are unique per event,
  // so a re-conflicted record always arrives under a fresh id and reopens.
  const [snoozed, setSnoozed] = useState<Set<string>>(new Set());

  const items = useMemo(() => list.data ?? [], [list.data]);
  const fresh = useMemo(() => items.filter((c) => !snoozed.has(c.id)), [items, snoozed]);

  const resolve = useMutation({
    mutationFn: async ({ group, winner }: { group: ConflictItem[]; winner: "local" | "server" }) => {
      for (const c of group) {
        await api.conflictResolve(c.id, winner);
      }
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: qk.conflicts });
      void queryClient.invalidateQueries({ queryKey: qk.syncStatus });
      void queryClient.invalidateQueries();
    },
  });

  if (!fresh.length) return null;

  const groups = groupConflicts(fresh);
  const snooze = () => setSnoozed(new Set(items.map((c) => c.id)));

  return (
    <Dialog
      open
      onClose={snooze}
      title={t("ui.conflictsPopupTitle", { count: items.length })}
      closeLabel={t("ui.conflictsLater")}
      size="lg"
    >
      <p className="mb-3 text-sm text-muted-foreground">{t("ui.conflictsPopupText")}</p>
      <div className="space-y-2">
        {groups.slice(0, 5).map(([key, group]) => (
          <ConflictCard
            key={key}
            group={group}
            resolving={resolve.isPending}
            onResolve={(winner) => resolve.mutate({ group, winner })}
          />
        ))}
        {groups.length > 5 && (
          <p className="text-xs text-muted-foreground">{t("ui.conflictsMore", { count: groups.length - 5 })}</p>
        )}
      </div>
      {resolve.isError && <p className="mt-2 text-xs text-destructive">{String(resolve.error)}</p>}
    </Dialog>
  );
}
