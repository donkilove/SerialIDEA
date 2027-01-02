//! Drive the native controller and event pump on an isolated Rune workbench.
use super::*;
use serialidea_core::rx_stream::MAX_STREAM_BYTES;
use serialidea_ui::{Editor, FileTask, Model};
use std::{
    fs,
    sync::{Arc, mpsc},
};

struct Host {
    app: Workbench,
    wakes: mpsc::Receiver<()>,
}

impl Host {
    fn attach(mut app: Workbench) -> Self {
        assert!(app.model.isolated);
        let (tx, wakes) = mpsc::channel();
        app.setup(Arc::new(move || {
            let _ = tx.send(());
        }));
        Self { app, wakes }
    }

    fn loopback() -> Self {
        let mut host = Self::attach(initial_state(&mut vec!["--simulate=loop".into()]));
        host.until(|m| m.tab().connected());
        host
    }

    // Consume real worker notifications. Timeout is only a failure bound.
    fn until(&mut self, done: impl Fn(&Model) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut tx = rune::Tx::default();
        while !done(&self.app.model) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || self.wakes.recv_timeout(remaining).is_err() {
                for t in &self.app.model.tabs {
                    eprintln!(
                        "{} {:?} rx={} tx={} hits={:?} error={}",
                        t.cfg.port, t.status, t.counter.rx, t.counter.tx, t.hits, t.error
                    );
                }
                panic!("Rune poll timed out, note={}", self.app.model.note);
            }
            self.app.poll(0., &mut tx);
        }
    }

    fn add_rule(&mut self, pattern: &str, response: &str, delay: &str, ending: usize) -> String {
        let mut form = Editor::new(None, &["", "", pattern, response, delay]);
        form.option = true;
        form.wire = Some(('T', 'N', ending));
        self.app.model.open_library_form(form);
        self.app.dispatch(Action::SaveRule);
        assert!(self.app.model.note.is_empty(), "{}", self.app.model.note);
        self.app.model.rules.last().unwrap().id.clone()
    }

    fn reply(&mut self, pattern: &str, response: &str) -> String {
        let id = self.add_rule(pattern, response, "0", 0);
        self.app.dispatch(Action::AutoReply);
        assert!(self.app.model.tab().auto_reply);
        id
    }

    fn send(&mut self, text: &str) {
        let t = self.app.model.tab_mut();
        t.cfg.ending = 0;
        t.input.replace_text(text);
        self.app.dispatch(Action::Send);
        assert!(self.app.model.note.is_empty(), "{}", self.app.model.note);
    }
}

#[test]
fn multiline_loopback_reaches_the_sequence_without_starting_a_reply_cycle() {
    let mut host = Host::attach(driver::workbench(true));
    host.app.dispatch(Action::Choose("SIM:LOOP".into()));
    host.app.dispatch(Action::Frame('N'));
    let forward = host.add_rule("ONE", "TWO\nx", "80", 2);
    let reverse = host.add_rule("TWO", "ONE\ny", "80", 2);
    let fence = host.add_rule("CHECK", "END", "120", 2);
    host.app.dispatch(Action::AutoReply);
    host.app.dispatch(Action::Connect);
    host.until(|m| m.tab().connected());

    let seq = &mut host.app.model.sequences[0];
    seq.loops = 1;
    seq.steps.truncate(1);
    let step = &mut seq.steps[0];
    step.payload = "ONE".into();
    step.ending = 2;
    step.delay_ms = 0;
    step.expect_pattern = "TWO\nx\n".into();
    step.timeout_ms = 5000;
    host.app.dispatch(Action::Sequence(0));
    assert!(host.app.model.tab().running, "{}", host.app.model.note);
    host.until(|m| !m.tab().running);
    let result = host.app.model.tab().sequence.as_ref().unwrap();
    assert_eq!((result.pass_count, result.fail_count), (1, 0), "{result:?}");

    // This independent reply is due strictly after any reverse reply
    // triggered by the first line. Wait for its RX, never for silence.
    host.send("CHECK\n");
    host.until(|m| m.tab().packets.iter().any(|p| !p.tx && p.bytes == b"END\n"));
    let tab = host.app.model.tab();
    assert!(!tab.hits.contains_key(&reverse), "{}", tab.copy_log());
    assert_eq!((tab.hits[&forward], tab.hits[&fence]), (1, 1));
    let rx: Vec<_> = tab
        .packets
        .iter()
        .filter(|p| !p.tx)
        .map(|p| p.bytes.as_slice())
        .collect();
    assert_eq!(
        rx,
        [b"ONE\n".as_slice(), b"TWO\n", b"x\n", b"CHECK\n", b"END\n"]
    );
}

#[test]
fn clearing_the_log_between_reads_keeps_automation_live_on_the_background_tab() {
    let mut host = Host::loopback();
    let rule = host.reply("PING", "ACK");
    host.send("PI");
    host.until(|m| m.tab().counter.rx == 2);
    let epoch = host.app.model.tab().epoch;
    host.app.dispatch(Action::Clear);
    assert!(host.app.model.tab().epoch > epoch);
    host.send("NG");
    // No UI poll between sending the suffix and switching away.
    host.app.dispatch(Action::New);
    host.until(|m| m.tabs[0].counter.rx >= 5);
    let active = host.app.model.tab();
    assert!(!active.auto_reply && active.hits.is_empty() && active.packets.is_empty());
    host.app.dispatch(Action::Switch(0));
    let t = host.app.model.tab();
    assert_eq!(t.hits[&rule], 1);
    assert_eq!((t.counter.tx, t.counter.rx), (5, 5));
    let wire = t
        .packets
        .iter()
        .map(|p| (p.tx, p.bytes.as_slice()))
        .collect::<Vec<_>>();
    let suffix = b"NG".as_slice();
    let reply = b"ACK".as_slice();
    assert_eq!(
        wire,
        [
            (true, suffix),
            (false, suffix),
            (true, reply),
            (false, reply)
        ]
    );
}

#[test]
fn frozen_raw_history_survives_reconnect_without_joining_two_device_streams() {
    let mut host = Host::loopback();
    let rule = host.reply("PING", "ACK");
    host.send("PI");
    host.until(|m| m.tab().counter.rx == 2);
    let t = host.app.model.tab_mut();
    let generation = t.generation;
    t.freeze();
    let frozen = t.copy_log();
    host.app.dispatch(Action::Plug);
    host.until(|m| m.tab().status == Status::Waiting);
    host.app.dispatch(Action::Restore("SIM:LOOP"));
    host.until(|m| m.tab().connected());
    host.send("NG");
    host.until(|m| m.tab().counter.rx >= 4);
    let t = host.app.model.tab();
    assert_eq!((t.generation, t.reconnect_count), (generation, 1));
    assert!(t.hits.is_empty());
    assert_eq!(t.copy_log(), frozen);

    host.send("PI");
    host.until(|m| m.tab().counter.rx == 6);
    host.send("NG");
    host.until(|m| m.tab().counter.rx >= 11);
    let t = host.app.model.tab_mut();
    assert_eq!(t.hits[&rule], 1);
    assert_eq!(t.copy_log(), frozen);
    t.direction = Some(false);
    t.search.replace_text("PING");
    t.freeze();
    assert_eq!(t.packets.len(), 10);
    assert_eq!(t.visible().len(), 1);
    assert_eq!(t.visible()[0].id, t.packets[7].id);
    assert_eq!(t.visible()[0].bytes, b"NG");
}

#[test]
fn split_utf8_beyond_the_analysis_window_drives_reply_and_sequence_once() {
    let mut host = Host::loopback();
    let rule = host.reply(":温度=42", "ACK");
    host.send(&".".repeat(MAX_STREAM_BYTES));
    host.until(|m| m.tab().counter.rx == MAX_STREAM_BYTES as u64);

    // The first byte of 温 lands at the end of a 4096-byte serial read.
    let payload = format!("{}:温度=42", ".".repeat(4094));
    let expected = (MAX_STREAM_BYTES + payload.len() + b"ACK".len()) as u64;
    let seq = &mut host.app.model.sequences[0];
    seq.loops = 1;
    seq.steps.truncate(1);
    let step = &mut seq.steps[0];
    step.payload = payload;
    step.ending = 0;
    step.delay_ms = 0;
    step.expect_pattern = "温度=42ACK".into();
    step.timeout_ms = 5000;
    host.app.dispatch(Action::Sequence(0));
    assert!(host.app.model.tab().running, "{}", host.app.model.note);
    host.until(|m| !m.tab().running);
    let result = host.app.model.tab().sequence.as_ref().unwrap();
    assert_eq!((result.pass_count, result.fail_count), (1, 0), "{result:?}");
    // Sequence completion can precede the packet batch containing the echo.
    host.until(|m| m.tab().counter.rx >= expected);
    let m = &mut host.app.model;
    assert_eq!(m.skipped_batches, 0);
    let t = m.tab_mut();
    assert_eq!(t.hits[&rule], 1);
    assert_eq!((t.counter.rx, t.counter.tx), (expected, expected));
    assert_eq!((t.counter.lost, t.counter.expired), (0, 0));
    t.direction = Some(false);
    t.search.replace_text(":温度=42");
    t.sync_filter(false);
    assert_eq!(t.visible().len(), 1);
    assert_eq!(t.visible()[0].bytes, &"温度=42".as_bytes()[1..]);
    assert!(t.copy_log().contains("温度=42"));
}

#[test]
fn failed_second_open_can_take_over_after_close_without_old_sequence_events() {
    let mut host = Host::loopback();
    host.app.dispatch(Action::New);
    host.app.dispatch(Action::Choose("SIM:LOOP".into()));
    host.app.dispatch(Action::Connect);
    host.app.dispatch(Action::Switch(0));
    host.until(|m| m.tabs[1].status == Status::Closed && !m.tabs[1].error.is_empty());
    assert!(host.app.model.tab().connected());
    assert_eq!(host.app.model.tabs[1].generation, 0);
    let next_id = host.app.model.tabs[1].id.clone();

    // Stop joins the sequence worker. Its terminal event is still queued
    // when the other session inherits index zero and opens the same port.
    host.app.dispatch(Action::Sequence(0));
    assert!(host.app.model.tab().running);
    host.app.dispatch(Action::StopSequence);
    assert!(host.app.model.note.is_empty(), "{}", host.app.model.note);
    host.app.dispatch(Action::Close(0));
    host.app.dispatch(Action::Connect);
    host.until(|m| m.tab().connected());
    host.send("only-new");
    host.until(|m| m.tab().counter.rx >= 8);
    let t = host.app.model.tab();
    assert_eq!(t.id, next_id);
    assert!(t.error.is_empty() && !t.running && t.sequence.is_none());
    assert_eq!((t.counter.rx, t.counter.tx, t.reconnect_count), (8, 8, 0));
    assert_eq!(t.packets.len(), 2);
    assert!(t.packets.iter().all(|p| p.bytes == b"only-new"));
}

#[test]
fn startup_replay_and_loopback_export_their_own_bytes_on_immediate_exit() {
    let dir = std::env::temp_dir().join(format!(
        "serialidea-edges-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("启动回放.bin");
    let replay = dir.join("replay.bin");
    let loopback = dir.join("loop.bin");
    let data = b"fixture\x00\xFF".repeat(512);
    fs::write(&input, &data).unwrap();
    let mut args = vec!["--replay".into(), input.to_string_lossy().into_owned()];
    let mut app = initial_state(&mut args);
    assert!(args.is_empty() && app.model.replay_loading);
    // Change focus before the host even installs its waker. Completion
    // must open the replay tab without changing the new tab or its draft.
    app.dispatch(Action::New);
    app.dispatch(Action::Choose("SIM:LOOP".into()));
    app.model.tab_mut().input.replace_text("second");
    app.dispatch(Action::Connect);
    let mut host = Host::attach(app);
    host.until(|m| m.tabs[0].counter.rx == data.len() as u64 && m.tabs[1].connected());
    assert_eq!(host.app.model.active, 1);
    assert_eq!(host.app.model.tab().input.text, "second");
    assert_eq!(host.app.model.replay_name.as_deref(), Some("启动回放.bin"));
    host.app.model.tab_mut().cfg.ending = 0;
    host.app.dispatch(Action::Send);
    host.until(|m| m.tab().counter.rx == 6);

    for (index, path) in [(1, &loopback), (0, &replay)] {
        host.app.dispatch(Action::Switch(index));
        let t = host.app.model.tab();
        let action = Action::File(FileTask::Binary, t.id.clone(), t.generation, path.clone());
        host.app.dispatch(action);
        assert!(host.app.model.note.is_empty(), "{}", host.app.model.note);
    }
    host.app.dispatch(Action::Close(0));
    host.app.dispatch(Action::Save);
    drop(host);
    assert_eq!(fs::read(&replay).unwrap(), data);
    assert_eq!(fs::read(&loopback).unwrap(), b"second");
    for path in [input, replay, loopback] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
