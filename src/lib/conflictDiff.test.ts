import { describe, expect, it } from "vitest";
import { conflictRow, diffFields, moneyCurrency } from "./conflictDiff";

describe("conflictRow", () => {
  it("unwraps the local push-op payload", () => {
    const local = JSON.stringify({
      deviceId: "d1", entity: "transactions", op: "upsert",
      payload: { id: "t1", amountMinor: 1549 },
    });
    expect(conflictRow(local)).toEqual({ id: "t1", amountMinor: 1549 });
  });

  it("accepts the bare server row", () => {
    const server = JSON.stringify({ id: "t1", amountMinor: 1549 });
    expect(conflictRow(server)).toEqual({ id: "t1", amountMinor: 1549 });
  });

  it("returns null on garbage", () => {
    expect(conflictRow("not json")).toBeNull();
    expect(conflictRow("[1,2]")).toBeNull();
    expect(conflictRow("null")).toBeNull();
  });
});

describe("diffFields", () => {
  it("reports only the fields that differ", () => {
    const a = { amountMinor: 1549, origAmountMinor: 11100, comment: "x" };
    const b = { amountMinor: 1549, origAmountMinor: 22200, comment: "x" };
    expect(diffFields(a, b)).toEqual(["origAmountMinor"]);
  });

  it("ignores sync meta fields even when they differ", () => {
    const a = { amountMinor: 100, version: 2, seq: 10, localDirty: 1, updatedAt: "t1" };
    const b = { amountMinor: 100, version: 3, seq: 20, localDirty: 0, updatedAt: "t2" };
    expect(diffFields(a, b)).toEqual([]);
  });

  it("treats missing and null as equal, missing vs value as different", () => {
    expect(diffFields({ comment: null }, {})).toEqual([]);
    expect(diffFields({ comment: "a" }, {})).toEqual(["comment"]);
  });
});

describe("moneyCurrency", () => {
  const accounts: Record<string, string> = { acc1: "USD", acc2: "EUR" };
  const lookup = (id: unknown) => (typeof id === "string" ? accounts[id] : undefined);

  it("origAmountMinor follows the original currency", () => {
    const row = { accountId: "acc1", origCurrency: "BYN" };
    expect(moneyCurrency("origAmountMinor", row, lookup)).toBe("BYN");
  });

  it("amountMinor follows the account currency", () => {
    expect(moneyCurrency("amountMinor", { accountId: "acc1" }, lookup)).toBe("USD");
    expect(moneyCurrency("toAmountMinor", { accountId: "acc1", toAccountId: "acc2" }, lookup)).toBe("EUR");
  });

  it("falls back to the row currency or BYN", () => {
    expect(moneyCurrency("targetMinor", { currency: "USD" }, lookup)).toBe("USD");
    expect(moneyCurrency("amountMinor", { accountId: "unknown" }, lookup)).toBe("BYN");
  });
});
