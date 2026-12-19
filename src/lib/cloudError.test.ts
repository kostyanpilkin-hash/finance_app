import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { cloudErrorText } from "./cloudError";

/** Recording stand-in for the i18next translator. */
function fakeT() {
  const calls: Array<{ key: string; params?: Record<string, unknown> }> = [];
  const t = ((key: string, params?: Record<string, unknown>) => {
    calls.push({ key, params });
    return key;
  }) as unknown as TFunction;
  return { t, calls };
}

describe("cloudErrorText", () => {
  it("translates a known code by its exact key", () => {
    const { t, calls } = fakeT();
    cloudErrorText(t, "unauthorized");
    expect(calls).toEqual([{ key: "cloud.errors.unauthorized", params: undefined }]);
  });

  it("falls back to the unknown key with the code as a param", () => {
    const { t, calls } = fakeT();
    cloudErrorText(t, "something_new");
    expect(calls).toEqual([{ key: "cloud.errors.unknown", params: { code: "something_new" } }]);
  });

  it("treats suffixed strings as unknown codes (cloud codes carry no suffixes)", () => {
    const { t, calls } = fakeT();
    cloudErrorText(t, "bad_code:3");
    expect(calls).toEqual([{ key: "cloud.errors.unknown", params: { code: "bad_code:3" } }]);
  });
});
