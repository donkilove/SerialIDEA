//! Use the same RX engine as the serial pump with a controlled monotonic clock.
//! Scheduler pauses must not turn a wire echo into a second device request.
use serialidea_core::{
    automation::RxAutomationEngine,
    rx_stream::{MAX_STREAM_BYTES, TextEncoding},
    settings::AutoReplyRule,
};
use std::time::{Duration, Instant};

fn delayed_ping() -> AutoReplyRule {
    AutoReplyRule {
        id: "forward".into(),
        name: "PING".into(),
        enabled: true,
        match_mode: "text".into(),
        match_pattern: "PING".into(),
        reply_payload: "PONG".into(),
        reply_mode: 'T',
        reply_checksum: 'N',
        reply_ending: 0,
        delay_ms: 100,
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
