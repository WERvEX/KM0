import { describe, expect, it } from "vitest";
import type { Database } from "./sql";
import { transaction } from "./sql";

describe("transaction", () => {
  it("does not leak nesting depth when BEGIN IMMEDIATE fails", () => {
    const executed: string[] = [];
    let failBegin = true;
    const fakeDb: Database = {
      exec(sql: string) {
        executed.push(sql);
        if (sql === "BEGIN IMMEDIATE" && failBegin) {
          failBegin = false;
          throw new Error("SQLITE_BUSY");
        }
      },
      prepare() {
        throw new Error("unused");
      },
      close() {},
    };
    expect(() => transaction(fakeDb, () => "nope")).toThrow("SQLITE_BUSY");
    expect(transaction(fakeDb, () => "ok")).toBe("ok");
    expect(executed).toEqual(["BEGIN IMMEDIATE", "BEGIN IMMEDIATE", "COMMIT"]);
  });
});
