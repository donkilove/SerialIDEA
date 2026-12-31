import type { AutoReplyRule } from "../types/serial";

export const DEFAULT_AUTO_REPLY_RULES: AutoReplyRule[] = [
  {
    id: "ar-at-ok",
    name: "AT 握手回复 OK",
    enabled: true,
    matchMode: "text",
    matchPattern: "AT",
    replyPayload: "OK",
    replyMode: "T",
    replyChecksum: "N",
    replyEnding: 1,
    delayMs: 10,
  },
  {
    id: "ar-modbus-03",
    name: "Modbus 03 模拟从站回复",
    enabled: false,
    matchMode: "hex",
    matchPattern: "01 03",
    replyPayload: "01 03 02 00 64",
    replyMode: "H",
    replyChecksum: "C",
    replyEnding: 0,
    delayMs: 15,
  },
];
