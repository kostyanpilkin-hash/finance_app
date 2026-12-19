import type { TFunction } from "i18next";

/** Cloud error codes the UI has a dedicated translation for. */
const KNOWN_CODES = new Set([
  "unauthorized",
  "client_outdated",
  "host_outdated",
  "count_mismatch",
  "family_not_empty",
  "family_importing",
  "not_host",
  "pending_ops",
  "bad_url",
  "insecure_url",
  "not_cloud_server",
  "host_unreachable",
  "foreign_data",
  "not_empty",
  "bad_key",
]);

/**
 * Localized text for a cloud command failure. Cloud codes are bare tokens
 * without suffixes (unlike LAN pairing's "bad_code:3"); anything unknown is
 * shown through the generic key with the code as a parameter.
 */
export function cloudErrorText(t: TFunction, code: string): string {
  if (KNOWN_CODES.has(code)) {
    return t(`cloud.errors.${code}`);
  }
  return t("cloud.errors.unknown", { code });
}

/** The cloud settings section is hidden unless the build or the db opts in. */
export const cloudUiEnabled = (settings?: Record<string, string>) =>
  import.meta.env.VITE_CLOUD_UI === "1" || settings?.cloud_ui === "1";
