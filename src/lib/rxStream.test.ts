import { describe, expect, it } from "vitest";
import {
  RxAnalysisStream,
  createStreamPatternState,
  findNewStreamMatch,
} from "./rxStream";

function bytes(text: string, encoding: "utf-8" | "gb18030" = "utf-8"): number[] {
  if (encoding === "utf-8") return Array.from(new TextEncoder().encode(text));
  const encoded = text.replace(/[^\x00-\x7f]/g, "");
  return Array.from(new TextEncoder().encode(encoded));
}

describe("RX cross-packet stream", () => {
  it.each([1, 2, 3, 4, 5, 6, 7, 8])(
    "matches text split at byte boundary %i",
    (splitAt) => {
      const payload = bytes("AT+READY");
      const stream = new RxAnalysisStream(1, "utf-8");
      const state = createStreamPatternState(stream, "text", "AT+READY");
      const first = payload.slice(0, splitAt);
      const second = payload.slice(splitAt);

      stream.append(first);
      if (!findNewStreamMatch(stream, state)) {
        stream.append(second);
        expect(findNewStreamMatch(stream, state)).toBe(true);
      }
    }
  );

  it("matches HEX and regex patterns across packet boundaries", () => {
    const hexStream = new RxAnalysisStream(1, "utf-8");
    const hexState = createStreamPatternState(hexStream, "hex", "AA 55 01");
    hexStream.append([0xaa, 0x55]);
    expect(findNewStreamMatch(hexStream, hexState)).toBe(false);
    hexStream.append([0x01]);
    expect(findNewStreamMatch(hexStream, hexState)).toBe(true);

    const regexStream = new RxAnalysisStream(2, "utf-8");
    const regexState = createStreamPatternState(regexStream, "regex", "TEMP=\\d+");
    regexStream.append(bytes("TEMP="));
    expect(findNewStreamMatch(regexStream, regexState)).toBe(false);
    regexStream.append(bytes("42"));
    expect(findNewStreamMatch(regexStream, regexState)).toBe(true);
  });

  it("does not repeat the same match on later packets", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "text", "OK");
    stream.append(bytes("OK"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    stream.append(bytes(" MORE"));
    expect(findNewStreamMatch(stream, state)).toBe(false);

    stream.append(bytes("OK"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });

  it("consumes every match in a snapshot instead of replaying old history", () => {
    for (const mode of ["text", "hex", "regex"] as const) {
      const stream = new RxAnalysisStream(1, "utf-8");
      const pattern = mode === "hex" ? "4F 4B" : "OK";
      const state = createStreamPatternState(stream, mode, pattern);
      stream.append(mode === "hex" ? [0x4f, 0x4b, 0x4f, 0x4b] : bytes("OK OK"));

      expect(findNewStreamMatch(stream, state)).toBe(true);
      stream.append(bytes("X"));
      expect(findNewStreamMatch(stream, state)).toBe(false);
    }
  });

  it("rejects lookaround regexes and handles safe zero-width anchors once", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    expect(() => createStreamPatternState(stream, "regex", "(?=OK)")).toThrow();
    const state = createStreamPatternState(stream, "regex", "^OK$");
    stream.append(bytes("OK"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    stream.append(bytes("X"));
    expect(findNewStreamMatch(stream, state)).toBe(false);
  });

  it("decodes a UTF-8 character split across byte boundaries", () => {
    const encoded = bytes("温度");
    const stream = new RxAnalysisStream(1, "utf-8");
    stream.append(encoded.slice(0, 2));
    stream.append(encoded.slice(2));
    expect(stream.snapshot().text).toBe("温度");
  });

  it("decodes and matches GB18030 text split across packets", () => {
    const stream = new RxAnalysisStream(1, "gb18030");
    const state = createStreamPatternState(stream, "text", "温度");
    stream.append([0xce]);
    expect(findNewStreamMatch(stream, state)).toBe(false);
    stream.append([0xc2, 0xb6, 0xc8]);
    expect(stream.snapshot().text).toBe("温度");
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });

  it("uses the subscription point as the sequence baseline", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    stream.append(bytes("OK old response"));
    const state = createStreamPatternState(stream, "text", "OK");
    expect(findNewStreamMatch(stream, state)).toBe(false);

    stream.append(bytes(" OK new response"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });

  it("matches regex that starts before the previous cursor and ends after it", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "regex", "BEGIN[\\s\\S]*?END");
    stream.append(bytes("BEGIN "));
    expect(findNewStreamMatch(stream, state)).toBe(false);
    stream.append(bytes("payload END"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    stream.append(bytes("BEGIN more END"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });

  it("keeps regex matches that begin beyond the old retry overlap window", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "regex", "^A.*B$");
    stream.append(bytes("A".repeat(10_000)));
    expect(findNewStreamMatch(stream, state)).toBe(false);
    stream.append(bytes("B"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });

  it("does not let a trimmed stream start satisfy a start anchor", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "regex", "^A.*B$");
    stream.append(bytes("X"));
    stream.append(bytes("A".repeat(65_536)));
    expect(findNewStreamMatch(stream, state)).toBe(false);
    stream.append(bytes("B"));
    expect(findNewStreamMatch(stream, state)).toBe(false);
  });

  it("preserves word-boundary context at a trimmed stream boundary", () => {
    const boundaryMatches = new RxAnalysisStream(1, "utf-8");
    const boundaryState = createStreamPatternState(boundaryMatches, "regex", "\\bOK\\b");
    boundaryMatches.append(bytes("XOK " + "a".repeat(65_533)));
    expect(boundaryMatches.snapshot().textStart).toBe(1);
    expect(findNewStreamMatch(boundaryMatches, boundaryState)).toBe(false);

    const nonBoundaryMatches = new RxAnalysisStream(2, "utf-8");
    const nonBoundaryState = createStreamPatternState(nonBoundaryMatches, "regex", "\\BOK");
    nonBoundaryMatches.append(bytes("XOK " + "a".repeat(65_533)));
    expect(findNewStreamMatch(nonBoundaryMatches, nonBoundaryState)).toBe(true);
  });

  it("does not rescan dense historical regex matches for every packet", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "regex", "A");
    stream.append(bytes("A".repeat(65_535)));
    expect(findNewStreamMatch(stream, state)).toBe(true);

    const started = performance.now();
    stream.append(bytes("A"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    expect(performance.now() - started).toBeLessThan(20);
  });

  it("finds a new dense regex hit after more than 512 historical matches", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "regex", "A");
    stream.append(bytes("A".repeat(4096)));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    stream.append(bytes("A"));
    expect(findNewStreamMatch(stream, state)).toBe(true);
    stream.append(bytes("X"));
    expect(findNewStreamMatch(stream, state)).toBe(false);
  });

  it("handles appendMany and oversized chunks without losing subsequent appendability", () => {
    const stream = new RxAnalysisStream(1, "utf-8");
    const state = createStreamPatternState(stream, "hex", "AA 55");
    const big = new Array<number>(70_000).fill(0x01);
    stream.appendMany([big, [0xaa]]);
    expect(findNewStreamMatch(stream, state)).toBe(false);
    stream.append([0x55]);
    expect(findNewStreamMatch(stream, state)).toBe(true);
  });
});
