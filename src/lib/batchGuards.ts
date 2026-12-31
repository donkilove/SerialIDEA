import type { AutoReplyRule, SessionEvent, SessionState } from "../types/serial";

export function analysisPacketsForEvent(
  event: Extract<SessionEvent, { kind: "packets" }>
) {
  return event.analysis_packets.length > 0 ? event.analysis_packets : event.packets;
}

export function batchTerminatesConnection(events: readonly SessionEvent[]): boolean {
  return events.some((event) => event.kind === "error" || event.kind === "closed");
}

export function canDispatchAutoReply(
  session:
    | Pick<
        SessionState,
        "status" | "connectionGeneration" | "autoReplyEnabled" | "fileSending"
      >
    | undefined,
  generation: number
): boolean {
  return (
    session !== undefined &&
    session.connectionGeneration === generation &&
    session.status === "connected" &&
    session.autoReplyEnabled &&
    !session.fileSending
  );
}

export function autoReplyRuleStillCurrent(
  rules: readonly AutoReplyRule[],
  captured: AutoReplyRule
): boolean {
  const current = rules.find((rule) => rule.id === captured.id);
  return (
    current !== undefined &&
    current.enabled &&
    current.matchMode === captured.matchMode &&
    current.matchPattern === captured.matchPattern &&
    current.replyPayload === captured.replyPayload &&
    current.replyMode === captured.replyMode &&
    current.replyChecksum === captured.replyChecksum &&
    current.replyEnding === captured.replyEnding &&
    current.delayMs === captured.delayMs
  );
}
