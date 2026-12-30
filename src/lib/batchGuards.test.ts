import { describe, expect, it } from "vitest";
import {
  analysisPacketsForEvent,
  batchTerminatesConnection,
  canDispatchAutoReply,
} from "./batchGuards";
import type { SessionEvent } from "../types/serial";

describe("session batch guards", () => {
  it("marks error and closed batches as terminal", () => {
    const packets: SessionEvent = {
      kind: "packets",
      packets: [],
      analysis_packets: [],
      rx: 0,
      tx: 0,
      lost: 0,
      expired: 0,
    };
    expect(batchTerminatesConnection([packets])).toBe(false);
    expect(batchTerminatesConnection([packets, { kind: "error", message: "gone" }])).toBe(true);
    expect(batchTerminatesConnection([{ kind: "closed" }])).toBe(true);
  });

  it("uses display packets as the normal analysis source and split packets across clear", () => {
    const packet = { id: 1, time: "t1", tx: false, bytes: [1] };
    const event = {
      kind: "packets" as const,
      packets: [packet],
      analysis_packets: [],
      rx: 1,
      tx: 0,
      lost: 0,
      expired: 0,
    };
    expect(analysisPacketsForEvent(event)).toBe(event.packets);
    const split = { ...event, analysis_packets: [{ ...packet, id: 2 }] };
    expect(analysisPacketsForEvent(split)).toBe(split.analysis_packets);
  });

  it("requires the same live connection generation before a delayed reply", () => {
    const session = {
      status: "connected" as const,
      connectionGeneration: 7,
      autoReplyEnabled: true,
      fileSending: false,
    };
    expect(canDispatchAutoReply(session, 7)).toBe(true);
    expect(canDispatchAutoReply(session, 8)).toBe(false);
    expect(canDispatchAutoReply({ ...session, status: "reconnecting" }, 7)).toBe(false);
  });
});
