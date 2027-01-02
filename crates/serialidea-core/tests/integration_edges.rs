//! Use the same RX engine as the serial pump with a controlled monotonic clock.
//! Scheduler pauses must not turn a wire echo into a second device request.
use serialidea_core::{
    automation::RxAutomationEngine,
    rx_stream::{MAX_STREAM_BYTES, TextEncoding},
    settings::AutoReplyRule,
};
use std::time::{Duration, Instant};

fn rule(id: &str, pattern: &str, reply: &str) -> AutoReplyRule {
    AutoReplyRule {
        id: id.into(),
        group: "默认规则集".into(),
        group_enabled: true,
        name: pattern.into(),
        enabled: true,
        match_mode: "text".into(),
        match_pattern: pattern.into(),
        reply_payload: reply.into(),
        reply_mode: 'T',
        reply_checksum: 'N',
        reply_ending: 0,
        delay_ms: 0,
    }
}

fn delayed_ping() -> AutoReplyRule {
    AutoReplyRule {
        delay_ms: 100,
        ..rule("forward", "PING", "PONG")
    }
}

#[test]
fn split_echo_at_window_rollover_satisfies_the_waiter_but_cannot_chain_replies() {
    let request = delayed_ping();
    let mut reverse = request.clone();
    reverse.id = "reverse".into();
    reverse.match_mode = "hex".into();
    reverse.match_pattern = "50 4F 4E 47".into();
    reverse.reply_payload = "PING".into();
    reverse.delay_ms = 0;

    let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![request, reverse]);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let generation = 7;
    engine.on_connect_opened(generation, false);
    engine.set_auto_reply_enabled(true);
    let mut prefix = vec![b'.'; MAX_STREAM_BYTES - 6];
    prefix.extend_from_slice(b"PING");
    assert!(engine.ingest_rx(generation, &prefix, at(0)).0.is_empty());
    assert!(engine.take_due_replies(generation, at(99)).is_empty());
    let replies = engine.take_due_replies(generation, at(100));
    assert_eq!(replies.len(), 1);
    let echo = &replies[0].wire_bytes;
    assert_eq!(echo, b"PONG");

    engine.arm_sequence_waiter("regex", "^PONG$").unwrap();
    let (first, matched) = engine.ingest_rx(generation, &echo[..2], at(101));
    assert!(first.is_empty() && !matched);
    let (last, matched) = engine.ingest_rx(generation, &echo[2..], at(102));
    assert!(last.is_empty() && matched);

    // A second, independent request with exactly the same bytes must work
    // even inside the guard interval. Feed back its reply after the original
    // rule's cooldown has expired, so cooldown alone cannot pass this check.
    let (independent, _) = engine.ingest_rx(generation, b"PONG", at(130));
    assert_eq!(independent.len(), 1);
    assert_eq!(independent[0].rule_id, "reverse");
    assert_eq!(independent[0].wire_bytes, b"PING");
    assert!(
        engine
            .ingest_rx(generation, &independent[0].wire_bytes, at(155))
            .0
            .is_empty()
    );
    assert!(engine.take_due_replies(generation, at(300)).is_empty());
}

#[test]
fn automatic_reopen_reusing_generation_discards_pending_reply_and_sequence_waiter() {
    let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![delayed_ping()]);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let generation = 9;
    engine.on_connect_opened(generation, false);
    engine.set_auto_reply_enabled(true);
    engine.arm_sequence_waiter("text", "PONG").unwrap();
    engine.ingest_rx(generation, b"PING", at(0));
    assert_eq!(
        engine.next_reply_wait(at(0), Duration::from_secs(1)),
        Duration::from_millis(100)
    );

    // The native reconnect path keeps the same ID, generation and log.
    // Only the new request should reply, on its own deadline.
    engine.on_disconnect();
    engine.on_connect_opened(generation, true);
    assert!(engine.auto_reply_enabled());
    let (replies, matched) = engine.ingest_rx(generation, b"PONG", at(10));
    assert!(replies.is_empty() && !matched);
    engine.ingest_rx(generation, b"PING", at(20));
    assert!(engine.take_due_replies(generation, at(100)).is_empty());
    let fresh = engine.take_due_replies(generation, at(120));
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].wire_bytes, b"PONG");
}

fn connected(rules: Vec<AutoReplyRule>) -> RxAutomationEngine {
    let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, rules);
    engine.on_connect_opened(1, false);
    engine.set_auto_reply_enabled(true);
    engine
}

#[test]
fn only_echo_bytes_are_suppressed_across_splits_and_coalesced_reads() {
    let now = Instant::now();
    let wire = "TWO\n温度\n";
    let input = format!("FIRST\n{wire}OTHER\nREAL");
    for split in 1..=input.len() {
        let mut engine = connected(vec![
            rule("first", "FIRST", "ACK"),
            rule("forward", "ONE", wire),
            rule("second", "ONE", "OTHER\n"),
            rule("reverse", "TWO", "ONE"),
            rule("middle", "温度", "ONE"),
            rule("last", "OTHER", "ONE"),
            rule("bridge", "FIRST\nREAL", "ONE"),
            rule("overlap", "ER\nREAL", "ONE"),
            rule("real", "REAL", "OK"),
        ]);
        assert_eq!(engine.ingest_rx(1, b"ONE", now).0.len(), 2);
        engine.arm_sequence_waiter("text", &input).unwrap();
        let (mut replies, matched) = engine.ingest_rx(1, &input.as_bytes()[..split], now);
        assert_eq!(matched, split == input.len());
        if !matched {
            let (rest, matched) = engine.ingest_rx(1, &input.as_bytes()[split..], now);
            assert!(matched, "split {split}");
            replies.extend(rest);
        }
        let ids: Vec<_> = replies.iter().map(|r| r.rule_id.as_str()).collect();
        assert_eq!(ids, ["first", "real"], "split {split}");
        assert!(
            engine
                .take_due_replies(1, now + Duration::from_secs(1))
                .is_empty()
        );
    }
}

#[test]
fn ambiguous_echo_waits_for_the_longest_wire_and_releases_the_rest_once() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for tail in [b"BC\n".as_slice(), b"BX\n", b"B"] {
        let mut engine = connected(vec![
            rule("short", "GO", "A"),
            rule("long", "GO", "ABC\n"),
            rule("reverse", "A", "GO"),
            rule("suffix", "B", "OK"),
        ]);
        assert_eq!(engine.ingest_rx(1, b"GO", at(0)).0.len(), 2);
        assert!(engine.ingest_rx(1, b"A", at(1)).0.is_empty());
        let mut replies = engine.ingest_rx(1, tail, at(2)).0;
        if tail == b"B" {
            assert!(replies.is_empty());
            assert_eq!(
                engine.next_reply_wait(at(2), Duration::from_secs(1)),
                Duration::from_millis(38)
            );
        }
        replies.extend(engine.take_due_replies(1, at(40)));
        if tail == b"BC\n" {
            assert!(replies.is_empty(), "{replies:?}");
        } else {
            assert_eq!(replies.len(), 1);
            assert_eq!(replies[0].rule_id, "suffix");
        }
        assert!(engine.take_due_replies(1, at(100)).is_empty());
    }
}

#[test]
fn adjacent_overlapping_echoes_keep_their_send_order() {
    let now = Instant::now();
    for chunk_size in 1..=5 {
        let mut engine = connected(vec![
            rule("short", "GO", "AB"),
            rule("long", "GO", "ABA"),
            rule("reverse", "BA", "GO"),
        ]);
        let sent = engine.ingest_rx(1, b"GO", now).0;
        let loopback = sent
            .into_iter()
            .flat_map(|r| r.wire_bytes)
            .collect::<Vec<_>>();
        assert_eq!(loopback, b"ABABA");
        for chunk in loopback.chunks(chunk_size) {
            assert!(
                engine.ingest_rx(1, chunk, now).0.is_empty(),
                "chunk {chunk_size}"
            );
        }
        let fresh = engine.ingest_rx(1, b"BA", now).0;
        assert_eq!(fresh.len(), 1, "chunk {chunk_size}");
        assert_eq!(fresh[0].rule_id, "reverse");
    }
}

#[test]
fn false_prefix_preserves_raw_matching_and_the_original_delay_and_cooldown() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for mismatch in [true, false] {
        let mut delayed = rule("delayed", "ASK\n", "OK");
        delayed.delay_ms = 60;
        let mut engine = connected(vec![
            rule("forward", "ASK", "ASK\nx\n"),
            rule("other", "ASK\n", "ACK"),
            rule("whole", "ASK\ny", "YES"),
            delayed,
        ]);
        assert_eq!(engine.ingest_rx(1, b"ASK", at(0)).0.len(), 1);
        engine.arm_sequence_waiter("text", "ASK\n").unwrap();
        let (replies, matched) = engine.ingest_rx(1, b"ASK\n", at(5));
        assert!(matched && replies.is_empty());
        assert!(engine.take_due_replies(2, at(40)).is_empty());
        let replies = if mismatch {
            engine.ingest_rx(1, b"y", at(10)).0
        } else {
            assert!(engine.take_due_replies(1, at(39)).is_empty());
            engine.take_due_replies(1, at(40))
        };
        assert_eq!(replies[0].rule_id, "other");
        if mismatch {
            assert_eq!(replies.len(), 2);
            assert_eq!(replies[1].rule_id, "whole");
        } else {
            assert_eq!(replies.len(), 1);
            assert_eq!(engine.ingest_rx(1, b"y", at(41)).0[0].rule_id, "whole");
        }
        assert!(engine.take_due_replies(1, at(64)).is_empty());
        assert_eq!(engine.take_due_replies(1, at(65))[0].rule_id, "delayed");
        assert!(engine.take_due_replies(1, at(200)).is_empty());
    }
}

#[test]
fn rejected_line_prefix_preserves_the_original_regex_packet_boundaries() {
    let now = Instant::now();
    let regex = |id, pattern| AutoReplyRule {
        match_mode: "regex".into(),
        ..rule(id, pattern, "OK")
    };
    let mut engine = connected(vec![
        rule("forward", "GO", "TWO\nx\n"),
        regex("synthetic", r"REAL\n$"),
        regex("packet", r"REAL\nT$"),
        regex("both", r"REAL\nTX$"),
    ]);
    assert_eq!(engine.ingest_rx(1, b"GO", now).0.len(), 1);
    let mut replies = engine.ingest_rx(1, b"REAL\nT", now).0;
    replies.extend(engine.ingest_rx(1, b"X", now).0);
    let ids: Vec<_> = replies.iter().map(|r| r.rule_id.as_str()).collect();
    assert_eq!(ids, ["packet", "both"]);
}

#[test]
fn pending_prefix_obeys_rule_changes_reconnect_and_the_exact_guard_deadline() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let sender = rule("sender", "GO", "VAL\nEND");
    let keep = rule("keep", "VAL", "OK");
    let mut changed = rule("changed", "VAL", "OLD");
    let mut engine = connected(vec![sender.clone(), keep.clone(), changed.clone()]);
    assert_eq!(engine.ingest_rx(1, b"GO", at(0)).0.len(), 1);
    assert!(engine.ingest_rx(1, b"VAL\n", at(1)).0.is_empty());
    changed.reply_payload = "NEW".into();
    engine.set_auto_reply_rules(vec![sender, keep, changed]);
    assert!(engine.ingest_rx(1, b"E", at(39)).0.is_empty());
    // A late last fragment cannot extend the 40 ms guard. The old
    // prefix belongs to the unchanged rule only.
    let ready = engine.ingest_rx(1, b"ND", at(40)).0;
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].rule_id, "keep");
    assert_eq!(engine.ingest_rx(1, b"GO", at(41)).0.len(), 1);
    assert!(engine.ingest_rx(1, b"VAL", at(42)).0.is_empty());
    engine.on_disconnect();
    engine.on_connect_opened(1, true);
    assert!(engine.take_due_replies(1, at(100)).is_empty());
    let ready = engine.ingest_rx(1, b"VAL", at(101)).0;
    assert_eq!(ready.len(), 2);
    assert_eq!(ready[1].wire_bytes, b"NEW");
}
