import { describe, expect, it } from "vitest";
import { compileSafeRegex, findRegexSpans, testSafeRegex } from "./safeRegex";

describe("linear-time user regex", () => {
  it("keeps catastrophic patterns linear", () => {
    const regex = compileSafeRegex("(a+)+$");
    expect(regex).not.toBeNull();
    const started = performance.now();
    expect(testSafeRegex(regex!, "a".repeat(28) + "!")).toBe(false);
    expect(performance.now() - started).toBeLessThan(500);
  });

  it("rejects lookaround syntax and reports safe match spans", () => {
    expect(compileSafeRegex("(?<=TEMP=)\\d+")).toBeNull();
    const regex = compileSafeRegex("TEMP=\\d+");
    expect(regex).not.toBeNull();
    expect(findRegexSpans(regex!, "TEMP=42 TEMP=7")).toEqual([
      { start: 0, end: 7 },
      { start: 8, end: 14 },
    ]);
  });

  it("rejects known RE2JS extensions that the Rust backend does not accept", () => {
    expect(compileSafeRegex("\\123")).toBeNull();
    expect(compileSafeRegex("\\B{start}")).toBeNull();
    expect(compileSafeRegex("\\p{L}")).toBeNull();
    expect(compileSafeRegex("\\P{L}")).toBeNull();
    expect(compileSafeRegex("[\\d]")).not.toBeNull();
  });

  it("rejects Rust-specific character classes and oversized repetitions", () => {
    expect(compileSafeRegex("[a&&b]")).toBeNull();
    expect(compileSafeRegex("[a--b]")).toBeNull();
    expect(compileSafeRegex("a{1000}")).toBeNull();
    expect(compileSafeRegex("a{129,}")).toBeNull();
    expect(compileSafeRegex("(a){256}")).toBeNull();
    expect(compileSafeRegex("a{1,256}b{1,256}")).toBeNull();
    expect(compileSafeRegex("a{1,128}b{1,128}")).toBeNull();
    expect(compileSafeRegex("a{128}")).not.toBeNull();
    expect(compileSafeRegex("(a){128}")).not.toBeNull();
    expect(compileSafeRegex("[[a]&&[b]]")).toBeNull();
  });

  it("rejects regex syntax that differs from the backend subset", () => {
    expect(compileSafeRegex("\\Qa.b\\E")).toBeNull();
    expect(compileSafeRegex("(?x)a b")).toBeNull();
    expect(compileSafeRegex("中".repeat(1366))).toBeNull();
    expect(compileSafeRegex("[]a&&b]")).toBeNull();
    expect(compileSafeRegex("[^]a&&b]")).toBeNull();
  });

  it("accepts common word-class and leading-bracket character-class patterns", () => {
    expect(compileSafeRegex("\\w+")).not.toBeNull();
    expect(compileSafeRegex("\\w+\\s*=\\s*\\d+")).not.toBeNull();
    expect(compileSafeRegex("[\\w.-]+=\\d+")).not.toBeNull();
    expect(compileSafeRegex("[]a]")).not.toBeNull();
    expect(compileSafeRegex("[^]a]")).not.toBeNull();
  });
});
