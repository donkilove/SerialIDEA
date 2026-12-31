import { describe, expect, it } from "vitest";
import type { HighlightRule } from "../types/serial";
import { compileHighlightRules, splitHighlightedText } from "./highlight";

const rules: HighlightRule[] = [
  { id: "error", pattern: "ERROR", isRegex: false, color: "red", enabled: true },
  { id: "ok", pattern: "OK", isRegex: false, color: "green", enabled: true },
  { id: "bad", pattern: "(", isRegex: true, color: "amber", enabled: true },
];

describe("highlight helpers", () => {
  it("compiles valid rules and ignores malformed regex", () => {
    const compiled = compileHighlightRules(rules);
    expect(compiled.map((rule) => rule.id)).toEqual(["error", "ok"]);
  });

  it("splits non-overlapping matches and preserves the first priority color", () => {
    const compiled = compileHighlightRules(rules);
    expect(splitHighlightedText("ERROR then OK", compiled)).toEqual({
      primaryColor: "red",
      segments: [
        { text: "ERROR", color: "red" },
        { text: " then ", color: null },
        { text: "OK", color: "green" },
      ],
    });
  });

  it("escapes literal patterns", () => {
    const literal = compileHighlightRules([
      { id: "dot", pattern: "A.B", isRegex: false, color: "blue", enabled: true },
    ]);
    expect(splitHighlightedText("A.B AXB", literal).segments).toEqual([
      { text: "A.B", color: "blue" },
      { text: " AXB", color: null },
    ]);
  });
});
