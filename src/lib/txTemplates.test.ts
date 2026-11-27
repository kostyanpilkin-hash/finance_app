import { describe, expect, it } from "vitest";
import { MAX_TEMPLATES, addTemplate, parseTemplates, removeTemplate, type TxTemplate } from "./txTemplates";

const tpl = (id: string, name: string): TxTemplate => ({ id, name, kind: "expense", accountId: "a1" });

describe("txTemplates", () => {
  it("parses valid entries and drops garbage", () => {
    expect(parseTemplates(undefined)).toEqual([]);
    expect(parseTemplates("not json")).toEqual([]);
    expect(parseTemplates('{"a":1}')).toEqual([]);
    const raw = JSON.stringify([tpl("1", "Кофе"), { id: "2", name: "x", kind: "bogus", accountId: "a" }, null]);
    expect(parseTemplates(raw)).toEqual([tpl("1", "Кофе")]);
  });
  it("replaces a same-named template and keeps newest first", () => {
    const list = addTemplate([tpl("1", "Кофе"), tpl("2", "Интернет")], tpl("3", " кофе "));
    expect(list.map((x) => x.id)).toEqual(["3", "2"]);
  });
  it("caps the list", () => {
    let list: TxTemplate[] = [];
    for (let i = 0; i < MAX_TEMPLATES + 3; i++) list = addTemplate(list, tpl(String(i), `t${i}`));
    expect(list).toHaveLength(MAX_TEMPLATES);
    expect(list[0].id).toBe(String(MAX_TEMPLATES + 2));
  });
  it("removes by id", () => {
    expect(removeTemplate([tpl("1", "a"), tpl("2", "b")], "1").map((x) => x.id)).toEqual(["2"]);
  });
});
