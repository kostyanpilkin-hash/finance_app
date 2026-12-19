import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { qk } from "@/lib/queryKeys";
import { useUsers } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import { RichSelect } from "@/components/ui/rich-select";
import { Field } from "@/components/ui/field";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useLocalSettings } from "./useLocalSettings";

/** Server-side bot settings mirror useLocalSettings but through the cloud API. */
function useCloudSettings(enabled: boolean) {
  const qc = useQueryClient();
  const settings = useQuery({ queryKey: qk.cloudSettings, queryFn: api.cloudSettingsGet, enabled });
  const set = useMutation({
    mutationFn: ({ key, value }: { key: string; value: string }) => api.cloudSettingSet(key, value),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.cloudSettings }),
  });
  const get = (key: string, fallback: string) => settings.data?.[key] || fallback;
  return { get, set: (key: string, value: string) => set.mutate({ key, value }) };
}

/** Telegram linking for cloud families: the server runs the family bot, so
 * there is no token field — a one-time code deep-links the user's chat. */
function CloudTgSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const status = useQuery({ queryKey: qk.cloudTg, queryFn: api.cloudTgStatus, refetchInterval: 15000 });
  const linkCode = useMutation({ mutationFn: api.cloudTgLinkCode });
  const unlink = useMutation({
    mutationFn: api.cloudTgUnlink,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: qk.cloudTg }),
  });
  const s = status.data;
  return (
    <div className="space-y-3 text-sm">
      {s?.linked ? (
        <div className="flex items-center gap-3">
          <span className="text-income">{t("ui.tgLinked")}</span>
          {s.botUsername && <span className="text-muted-foreground">@{s.botUsername}</span>}
          <Button size="sm" variant="outline" loading={unlink.isPending} onClick={() => unlink.mutate()}>
            {t("cloud.tgUnlink")}
          </Button>
        </div>
      ) : linkCode.data ? (
        <div className="space-y-2">
          <div className="flex items-center gap-3">
            <code className="rounded bg-muted px-3 py-1.5 text-2xl font-semibold tracking-widest">
              {linkCode.data.code}
            </code>
            <Button size="sm" variant="outline" onClick={() => void openUrl(linkCode.data.deepLink)}>
              {t("cloud.tgOpenBot")}
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">{t("cloud.tgLinkHint")}</p>
        </div>
      ) : (
        <div className="space-y-2">
          <Button size="sm" loading={linkCode.isPending} onClick={() => linkCode.mutate()}>
            {t("cloud.tgLink")}
          </Button>
          {linkCode.isError && <p className="text-xs text-destructive">{String(linkCode.error)}</p>}
        </div>
      )}
    </div>
  );
}

export function TgSection() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const sync = useQuery({ queryKey: qk.syncStatus, queryFn: api.syncStatus });
  const [token, setToken] = useState("");
  const status = useQuery({
    queryKey: qk.tgStatus,
    queryFn: api.tgStatus,
    refetchInterval: 15000,
    enabled: sync.data?.kind !== "cloud",
  });
  const users = useUsers();
  const [code, setCode] = useState<Record<string, string>>({});
  const connect = useMutation({
    mutationFn: () => api.tgConnect(token),
    onSuccess: () => { setToken(""); queryClient.invalidateQueries({ queryKey: qk.tgStatus }); },
  });
  const disconnect = useMutation({
    mutationFn: api.tgDisconnect,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: qk.tgStatus }),
  });
  const pair = useMutation({
    mutationFn: (userId: string) => api.tgPairCode(userId),
    onSuccess: (c, userId) => setCode((s) => ({ ...s, [userId]: c })),
  });
  const s = status.data;
  const stamp = (iso?: string | null) => (iso ? new Date(iso).toLocaleString(i18n.language) : "—");
  const health = s?.health ?? "stopped";
  if (sync.data?.kind === "cloud") {
    return <CloudTgSection />;
  }
  return (
    <div className="space-y-3 text-sm">
      {s?.enabled && (
        <div className="space-y-1 rounded-xl bg-muted/60 p-3">
          <div className="flex items-center gap-2 font-medium">
            <span className={cn("h-2.5 w-2.5 rounded-full",
              health === "ok" ? "bg-income" : health === "offline" ? "bg-amber-500" : "bg-muted-foreground")} />
            {t(`settings.bot.status.${health}`)}
          </div>
          <div className="text-xs text-muted-foreground">{t("settings.bot.lastMessage")}: {stamp(s.status?.lastMessage)}</div>
          {s.status?.lastError && (
            <div className="text-xs text-destructive">
              {t("settings.bot.lastError")} ({stamp(s.status.lastErrorAt)}): {s.status.lastError}
            </div>
          )}
          {s.logPath && <div className="break-all text-xs text-muted-foreground">{t("settings.bot.log")}: {s.logPath}</div>}
        </div>
      )}
      {!s?.enabled ? (
        <div className="space-y-2">
          <Field label={t("ui.tgToken")}>
            <Input type="password"
              placeholder="Bot token (BotFather)" value={token} onChange={(e) => setToken(e.target.value)} />
          </Field>
          <Button size="sm" onClick={() => connect.mutate()} disabled={!token.trim() || connect.isPending}>
            {t("ui.connect")}
          </Button>
          {connect.isError && <p className="text-destructive">{String(connect.error)}</p>}
        </div>
      ) : (
        <>
          <div className="flex items-center gap-3">
            <span>@{s.username} — {t("ui.connected")}</span>
            <Button size="sm" variant="outline" onClick={() => disconnect.mutate()}>{t("ui.disconnect")}</Button>
          </div>
          <div className="space-y-2">
            {(users.data ?? []).map((u) => {
              const linked = s.linked?.some(([uid]) => uid === u.id);
              return (
                <div key={u.id} className="flex items-center gap-3">
                  <span className="w-32">{u.name}</span>
                  {linked ? (
                    <span className="text-income">{t("ui.tgLinked")}</span>
                  ) : code[u.id] ? (
                    <code className="rounded bg-muted px-2 py-1 text-lg font-semibold tracking-widest">{code[u.id]}</code>
                  ) : (
                    <Button size="sm" variant="outline" onClick={() => pair.mutate(u.id)}>{t("ui.tgPair")}</Button>
                  )}
                </div>
              );
            })}
            {pair.isPending === false && Object.keys(code).length > 0 && (
              <p className="text-xs text-muted-foreground">{t("ui.tgPairHint")}</p>
            )}
          </div>
        </>
      )}
    </div>
  );
}

export function BotNotifySection() {
  const { t } = useTranslation();
  const sync = useQuery({ queryKey: qk.syncStatus, queryFn: api.syncStatus });
  const local = useLocalSettings();
  const cloudMode = sync.data?.kind === "cloud";
  const cloud = useCloudSettings(cloudMode);
  // Both hooks run unconditionally (rules of hooks); the mode picks one.
  const get = cloudMode ? cloud.get : local.get;
  const set = cloudMode ? cloud.set : local.set;
  const input = "inline-block w-40";
  const toggle = (key: string, fallback: string, label: string) => (
    <Checkbox className="min-w-52 font-medium" checked={get(key, fallback) === "1"} label={label}
      onCheckedChange={(v) => set(key, v ? "1" : "0")} />
  );
  const time = (key: string, fallback: string) => (
    <Input type="time" className={input} value={get(key, fallback)}
      onChange={(e) => e.target.value && set(key, e.target.value)} />
  );
  const row = (children: React.ReactNode, hint?: string) => (
    <div className="space-y-1 border-b border-border/50 pb-3 last:border-0">
      <div className="flex flex-wrap items-center gap-3">{children}</div>
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  );
  return (
    <div className="space-y-3 text-sm">
      {row(<>{toggle("bot_daily_enabled", "1", t("settings.bot.daily"))}<span>{t("settings.bot.at")}</span>{time("bot_daily_time", "23:00")}</>)}
      {row(<>
        {toggle("bot_weekly_enabled", "0", t("settings.bot.weekly"))}
        <RichSelect className={input} value={get("bot_weekly_day", "7")} onChange={(v) => set("bot_weekly_day", v)}
          items={[1, 2, 3, 4, 5, 6, 7].map((d) => ({ value: String(d), label: t(`ui.wd.${d}`) }))} />
        <span>{t("settings.bot.at")}</span>{time("bot_weekly_time", "20:00")}
      </>, t("settings.bot.weeklyHint"))}
      {row(<>
        {toggle("bot_monthly_enabled", "0", t("settings.bot.monthly"))}
        <RichSelect className={input} value={get("bot_monthly_day", "1")} onChange={(v) => set("bot_monthly_day", v)}
          items={Array.from({ length: 31 }, (_, i) => ({ value: String(i + 1), label: String(i + 1) }))} />
        <span>{t("settings.bot.day")}</span>
        <span>{t("settings.bot.at")}</span>{time("bot_monthly_time", "20:00")}
      </>, t("settings.bot.monthlyHint"))}
      {row(<>{toggle("bot_reminders_enabled", "1", t("settings.bot.reminders"))}<span>{t("settings.bot.at")}</span>{time("bot_reminders_time", "10:00")}</>,
        t("settings.bot.remindersHint"))}
      {row(<>
        {toggle("bot_quiet_enabled", "0", t("settings.bot.quiet"))}
        <span>{t("settings.bot.from")}</span>{time("bot_quiet_from", "23:30")}
        <span>{t("settings.bot.to")}</span>{time("bot_quiet_to", "08:00")}
      </>, t("settings.bot.quietHint"))}
    </div>
  );
}
