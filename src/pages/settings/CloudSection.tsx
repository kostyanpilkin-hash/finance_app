import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { relaunch } from "@tauri-apps/plugin-process";
import { listen } from "@tauri-apps/api/event";
import { RefreshCw } from "lucide-react";
import { api } from "@/lib/api";
import { qk, invalidateMoney } from "@/lib/queryKeys";
import { cloudErrorText } from "@/lib/cloudError";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Field } from "@/components/ui/field";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog } from "@/components/ui/dialog";

interface UploadProgress {
  entity: string;
  sent: number;
  total: number;
}

function localTime(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d.toLocaleString();
}

export function CloudSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const status = useQuery({ queryKey: qk.cloudStatus, queryFn: api.cloudStatus, refetchInterval: 15000 });
  const sync = useQuery({ queryKey: qk.syncStatus, queryFn: api.syncStatus, refetchInterval: 10000 });
  const [url, setUrl] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [carryTelegram, setCarryTelegram] = useState(true);
  const [progress, setProgress] = useState<UploadProgress | null>(null);
  const [replaceOpen, setReplaceOpen] = useState(false);

  // Upload progress rides a backend event; reset when a new upload starts.
  useEffect(() => {
    const unlisten = listen<UploadProgress>("cloud-upload-progress", (e) => setProgress(e.payload));
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  const s = status.data;
  const shownUrl = url ?? s?.defaultUrl ?? "";
  const busy = progress != null;

  const finishThenRelaunch = async () => {
    await new Promise((r) => setTimeout(r, 1200));
    await relaunch();
  };
  const upload = useMutation({
    mutationFn: () => {
      setProgress({ entity: "", sent: 0, total: 0 });
      return api.cloudUpload(shownUrl.trim(), code.trim(), deviceName.trim() || "device", carryTelegram);
    },
    onSuccess: finishThenRelaunch,
    onError: () => setProgress(null),
  });
  const connect = useMutation({
    mutationFn: () => api.cloudConnect(shownUrl.trim(), code.trim(), deviceName.trim() || "device"),
    onSuccess: finishThenRelaunch,
  });
  const connectReplace = useMutation({
    mutationFn: api.cloudConnectReplace,
    onSuccess: finishThenRelaunch,
  });
  const syncNow = useMutation({
    mutationFn: api.syncNow,
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: qk.syncStatus });
      invalidateMoney(queryClient);
    },
  });

  if (status.isPending) {
    return <div className="h-8 animate-pulse rounded-lg bg-muted/60" />;
  }

  // Connected cloud client: server address, exchange state, manual sync.
  if (s?.kind === "cloud") {
    const lastSync = localTime(sync.data?.lastSyncAt);
    return (
      <div className="space-y-3 text-sm">
        <div className="flex items-center justify-between gap-2">
          <div className="mb-1 font-medium">{t("cloud.connected")}</div>
          <Button size="sm" variant="outline" loading={syncNow.isPending} onClick={() => syncNow.mutate()}>
            <RefreshCw className="h-3.5 w-3.5" />
            {t("ui.syncNow")}
          </Button>
        </div>
        {s.url && <code className="block text-sm font-semibold">{s.url}</code>}
        <p className="text-xs text-muted-foreground">
          {lastSync ? t("ui.lastSyncAt", { time: lastSync }) : t("ui.neverSynced")}
        </p>
        {(sync.data?.pendingOps ?? 0) > 0 && (
          <p className="text-xs text-muted-foreground">{t("cloud.pending", { count: sync.data?.pendingOps ?? 0 })}</p>
        )}
        {sync.data?.reconcile && <p className="text-xs text-amber-600 dark:text-amber-400">{t("cloud.reconciling")}</p>}
      </div>
    );
  }

  const isHost = s?.mode === "host";
  const activeError = upload.error ?? connect.error ?? connectReplace.error;
  const errorText = activeError ? cloudErrorText(t, String(activeError).replace(/^Error: /, "")) : null;
  const foreignData = String(activeError ?? "").includes("foreign_data");
  const done = upload.isSuccess || connect.isSuccess || connectReplace.isSuccess;

  return (
    <div className="space-y-4 text-sm">
      {!isHost && <p className="text-xs text-muted-foreground">{t("cloud.uploadFromHost")}</p>}
      <div className="flex flex-wrap gap-3">
        <Field label={t("cloud.serverUrl")} className="min-w-52 flex-1">
          <Input value={shownUrl} disabled={busy} onChange={(e) => setUrl(e.target.value)} />
        </Field>
        <Field label={t("cloud.code")} className="w-28">
          <Input className="tracking-widest" value={code} disabled={busy} onChange={(e) => setCode(e.target.value)} />
        </Field>
        <Field label={t("cloud.deviceName")} className="min-w-40 flex-1">
          <Input value={deviceName} disabled={busy} onChange={(e) => setDeviceName(e.target.value)} />
        </Field>
      </div>
      {isHost && (
        <Checkbox
          checked={carryTelegram}
          disabled={busy}
          label={t("cloud.carryTelegram")}
          onCheckedChange={(v) => setCarryTelegram(v)}
        />
      )}
      {progress != null && (
        <div className="space-y-1">
          <div className="text-xs text-muted-foreground">
            {progress.entity
              ? t("cloud.progressEntity", { entity: progress.entity, sent: progress.sent, total: progress.total })
              : t("cloud.progressStart")}
          </div>
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
            <div
              className="h-full rounded-full bg-primary transition-all"
              style={{ width: `${progress.total > 0 ? Math.round((progress.sent / progress.total) * 100) : 0}%` }}
            />
          </div>
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        {isHost && (
          <Button
            size="sm"
            loading={busy}
            disabled={!shownUrl.trim() || !code.trim() || done}
            onClick={() => upload.mutate()}
          >
            {t("cloud.upload")}
          </Button>
        )}
        <Button
          size="sm"
          variant={isHost ? "outline" : "default"}
          loading={connect.isPending}
          disabled={busy || !shownUrl.trim() || !code.trim() || done}
          onClick={() => connect.mutate()}
        >
          {t("cloud.connect")}
        </Button>
      </div>
      {done && <p className="text-xs text-income">{t("cloud.doneRestart")}</p>}
      {errorText && !foreignData && <p className="text-xs text-destructive">{errorText}</p>}
      {foreignData && (
        <div className="space-y-2 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3">
          <p className="text-xs">{t("cloud.foreignHint")}</p>
          <Button size="sm" variant="outline" onClick={() => setReplaceOpen(true)}>
            {t("cloud.replaceData")}
          </Button>
        </div>
      )}
      <Dialog open={replaceOpen} onClose={() => setReplaceOpen(false)} title={t("cloud.replaceTitle")} closeLabel={t("ui.close")}>
        <p className="mb-4 text-sm text-muted-foreground">{t("cloud.replaceText")}</p>
        <div className="flex justify-end gap-2">
          <Button size="sm" variant="outline" onClick={() => setReplaceOpen(false)}>
            {t("ui.cancel")}
          </Button>
          <Button
            size="sm"
            variant="destructive"
            loading={connectReplace.isPending}
            onClick={() => {
              setReplaceOpen(false);
              connectReplace.mutate();
            }}
          >
            {t("cloud.replaceConfirm")}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}
