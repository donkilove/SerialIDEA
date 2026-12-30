import type { SessionEvent, SessionState } from "../types/serial";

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
