use crate::codec;
use crate::rx_stream::{
    MAX_STREAM_BYTES, MatchMode, RxAnalysisStream, StreamPatternState, TextEncoding,
};
use crate::settings::{AutoReplyRule, CommandSequence, SequenceStep};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const REPLY_GUARD: Duration = Duration::from_millis(40);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepRunStatus {
    Idle,
    Running,
    Pass,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRunResult {
    pub status: StepRunStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceRunState {
    pub sequence_id: String,
    pub current_loop: u32,
    pub total_loops: u32,
    pub pass_count: u64,
    pub fail_count: u64,
    pub step_statuses: HashMap<String, StepRunResult>,
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct ReadyAutoReply {
    pub rule_id: String,
    pub wire_bytes: Vec<u8>,
}

struct PendingAutoReply {
    due_at: Instant,
    generation: u64,
    rule_snapshot: AutoReplyRule,
    wire_bytes: Vec<u8>,
}

struct RecentReply {
    dispatched: Instant,
    rx_start: usize,
    wire: Vec<u8>,
}

struct SequenceWaiter {
    matcher: StreamPatternState,
    matched_at: Option<Instant>,
    deadline: Option<Instant>,
}

fn rules_equal(a: &AutoReplyRule, b: &AutoReplyRule) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.enabled == b.enabled
        && a.match_mode == b.match_mode
        && a.match_pattern == b.match_pattern
        && a.reply_payload == b.reply_payload
        && a.reply_mode == b.reply_mode
        && a.reply_checksum == b.reply_checksum
        && a.reply_ending == b.reply_ending
        && a.delay_ms == b.delay_ms
}

fn rule_still_current(rules: &[AutoReplyRule], captured: &AutoReplyRule) -> bool {
    rules
        .iter()
        .find(|rule| rule.id == captured.id)
        .is_some_and(|current| current.enabled && rules_equal(current, captured))
}

pub struct RxAutomationEngine {
    generation: u64,
    encoding: TextEncoding,
    file_sending: bool,
    stream: RxAnalysisStream,
    auto_reply_enabled: bool,
    auto_reply_rules: Vec<AutoReplyRule>,
    auto_reply_matchers: HashMap<String, StreamPatternState>,
    auto_reply_cooldowns: HashMap<String, Instant>,
    // A loopback can feed one rule's output straight into another rule. Only
    // suppress an exact recent echo, and never hide RX from a sequence waiter.
    recent_replies: VecDeque<RecentReply>,
    auto_reply_hits: HashMap<String, u64>,
    hit_epoch: u64,
    pending_replies: Vec<PendingAutoReply>,
    sequence_waiter: Option<SequenceWaiter>,
    sequence_cancel: Option<Arc<AtomicBool>>,
}

impl RxAutomationEngine {
    pub fn new(encoding: TextEncoding, rules: Vec<AutoReplyRule>) -> Self {
        Self {
            generation: 0,
            encoding,
            file_sending: false,
            stream: RxAnalysisStream::new(0, encoding),
            auto_reply_enabled: false,
            auto_reply_rules: rules,
            auto_reply_matchers: HashMap::new(),
            auto_reply_cooldowns: HashMap::new(),
            recent_replies: VecDeque::new(),
            auto_reply_hits: HashMap::new(),
            hit_epoch: 0,
            pending_replies: Vec::new(),
            sequence_waiter: None,
            sequence_cancel: None,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn auto_reply_enabled(&self) -> bool {
        self.auto_reply_enabled
    }

    pub fn file_sending(&self) -> bool {
        self.file_sending
    }

    pub fn hits(&self) -> HashMap<String, u64> {
        self.auto_reply_hits.clone()
    }

    pub fn cancel_sequence(&mut self) {
        if let Some(flag) = self.sequence_cancel.take() {
            flag.store(true, Ordering::Release);
        }
        self.sequence_waiter = None;
    }

    pub fn register_sequence_cancel(&mut self, flag: Arc<AtomicBool>) {
        self.cancel_sequence();
        self.sequence_cancel = Some(flag);
    }

    pub fn clear_sequence_cancel_if_same(&mut self, flag: &Arc<AtomicBool>) {
        if self
            .sequence_cancel
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, flag))
        {
            self.sequence_cancel = None;
            self.sequence_waiter = None;
        }
    }

    fn superseded(&self, flag: &AtomicBool) -> bool {
        self.sequence_cancel
            .as_deref()
            .is_some_and(|current| !std::ptr::eq(current, flag))
    }

    fn clear_replies(&mut self) {
        self.pending_replies.clear();
        self.auto_reply_cooldowns.clear();
        self.recent_replies.clear();
        self.auto_reply_matchers.clear();
    }

    pub fn on_connect_opened(&mut self, generation: u64, preserve_log: bool) {
        self.generation = generation;
        self.file_sending = false;
        self.clear_replies();
        self.cancel_sequence();
        if !preserve_log || self.stream.generation() != generation {
            self.stream = RxAnalysisStream::new(generation, self.encoding);
        }
    }

    pub fn on_disconnect(&mut self) {
        self.generation = 0;
        self.file_sending = false;
        self.clear_replies();
        self.cancel_sequence();
        self.stream = RxAnalysisStream::new(0, self.encoding);
    }

    pub fn set_encoding(&mut self, encoding: TextEncoding) {
        if self.encoding == encoding {
            return;
        }
        self.encoding = encoding;
        self.stream = RxAnalysisStream::new(self.generation, encoding);
        self.clear_replies();
    }

    pub fn set_file_sending(&mut self, active: bool) {
        self.file_sending = active;
        self.clear_replies();
        self.stream = RxAnalysisStream::new(self.generation, self.encoding);
    }

    pub fn set_auto_reply_enabled(&mut self, enabled: bool) {
        self.auto_reply_enabled = enabled;
        if !enabled {
            self.clear_replies();
            if self.sequence_waiter.is_none() {
                self.stream = RxAnalysisStream::new(self.generation, self.encoding);
            }
        }
    }

    pub fn set_auto_reply_rules(&mut self, rules: Vec<AutoReplyRule>) {
        // Cancel pending replies & matchers whose rule was removed, disabled, or edited.
        self.pending_replies
            .retain(|pending| rule_still_current(&rules, &pending.rule_snapshot));
        for old in &self.auto_reply_rules {
            if !rule_still_current(&rules, old) {
                self.auto_reply_matchers.remove(&old.id);
                self.auto_reply_cooldowns.remove(&old.id);
            }
        }
        self.auto_reply_hits
            .retain(|id, _| rules.iter().any(|rule| rule.id == *id));
        self.auto_reply_rules = rules;
    }

    pub fn reset_hits(&mut self) -> HashMap<String, u64> {
        self.hit_epoch = self.hit_epoch.saturating_add(1);
        self.auto_reply_hits.clear();
        self.auto_reply_hits.clone()
    }

    pub(crate) fn hit_epoch(&self) -> u64 {
        self.hit_epoch
    }

    pub fn record_hit(&mut self, rule_id: &str) -> HashMap<String, u64> {
        if self.auto_reply_rules.iter().any(|rule| rule.id == rule_id) {
            *self.auto_reply_hits.entry(rule_id.to_string()).or_insert(0) += 1;
        }
        self.auto_reply_hits.clone()
    }

    pub fn arm_sequence_waiter(&mut self, mode: &str, pattern: &str) -> Result<(), String> {
        self.arm_waiter(mode, pattern, None).map(|_| ())
    }

    fn arm_waiter(
        &mut self,
        mode: &str,
        pattern: &str,
        timeout: Option<Duration>,
    ) -> Result<Instant, String> {
        let matcher = StreamPatternState::create(&self.stream, mode, pattern)?;
        // Lock contention and regex compilation precede the request.
        let start = Instant::now();
        self.sequence_waiter = Some(SequenceWaiter {
            matcher,
            matched_at: None,
            deadline: timeout.map(|duration| start + duration),
        });
        Ok(start)
    }

    pub fn is_sequence_waiter_matched(&self) -> bool {
        self.matched_at().is_some()
    }

    fn matched_at(&self) -> Option<Instant> {
        self.sequence_waiter.as_ref()?.matched_at
    }

    pub fn clear_sequence_waiter(&mut self) {
        self.sequence_waiter = None;
    }

    pub fn next_reply_wait(&self, now: Instant, max_wait: Duration) -> Duration {
        self.pending_replies
            .iter()
            .map(|pending| pending.due_at.saturating_duration_since(now))
            .min()
            .map_or(max_wait, |wait| wait.min(max_wait))
    }

    pub fn take_due_replies(&mut self, generation: u64, now: Instant) -> Vec<ReadyAutoReply> {
        if generation != self.generation || generation == 0 {
            return Vec::new();
        }
        if !self.auto_reply_enabled || self.file_sending {
            self.pending_replies.clear();
            return Vec::new();
        }
        let mut ready = Vec::new();
        let mut remaining = Vec::new();
        for pending in std::mem::take(&mut self.pending_replies) {
            if pending.due_at > now {
                remaining.push(pending);
                continue;
            }
            if pending.generation == generation
                && rule_still_current(&self.auto_reply_rules, &pending.rule_snapshot)
            {
                ready.push(ReadyAutoReply {
                    rule_id: pending.rule_snapshot.id,
                    wire_bytes: pending.wire_bytes,
                });
            }
        }
        self.pending_replies = remaining;
        self.guard_replies(&ready, now);
        ready
    }

    fn guard_replies(&mut self, replies: &[ReadyAutoReply], now: Instant) {
        if replies.is_empty() {
            return;
        }
        let mut size: usize = self.recent_replies.iter().map(|r| r.wire.len()).sum();
        for reply in replies {
            self.auto_reply_cooldowns.insert(reply.rule_id.clone(), now);
            if self.auto_reply_rules.len() > 1 {
                size += reply.wire_bytes.len();
                self.recent_replies.push_back(RecentReply {
                    dispatched: now,
                    rx_start: self.stream.cursor().byte,
                    wire: reply.wire_bytes.clone(),
                });
                while size > MAX_STREAM_BYTES
                    && let Some(old) = self.recent_replies.pop_front()
                {
                    size -= old.wire.len();
                }
            }
        }
    }

    pub fn ingest_rx(
        &mut self,
        generation: u64,
        bytes: &[u8],
        now: Instant,
    ) -> (Vec<ReadyAutoReply>, bool) {
        if bytes.is_empty() || generation == 0 || generation != self.generation {
            return (Vec::new(), false);
        }
        let can_auto_reply = self.auto_reply_enabled
            && !self.file_sending
            && self.auto_reply_rules.iter().any(|r| r.enabled);
        let has_waiter = self.sequence_waiter.is_some();
        if !can_auto_reply && !has_waiter {
            return (Vec::new(), false);
        }

        // Initialize matchers BEFORE appending bytes so newly enabled rules see this packet.
        if can_auto_reply {
            let stream_token = self.stream.token();
            for rule in &self.auto_reply_rules {
                if !rule.enabled {
                    continue;
                }
                let needs_create = match self.auto_reply_matchers.get(&rule.id) {
                    Some(existing) => {
                        existing.token() != stream_token
                            || MatchMode::parse(&rule.match_mode) != Some(existing.mode())
                            || existing.pattern() != rule.match_pattern
                    }
                    None => true,
                };
                if needs_create
                    && let Ok(matcher) = StreamPatternState::create(
                        &self.stream,
                        &rule.match_mode,
                        &rule.match_pattern,
                    )
                {
                    self.auto_reply_matchers.insert(rule.id.clone(), matcher);
                }
            }
        }

        self.stream.append(bytes);

        let mut sequence_matched = false;
        if let Some(waiter) = self.sequence_waiter.as_mut()
            && waiter.matched_at.is_none()
            && waiter.deadline.is_none_or(|deadline| now <= deadline)
            && waiter.matcher.find_new_match(&self.stream)
        {
            waiter.matched_at = Some(now);
            sequence_matched = true;
        }

        let mut immediate = Vec::new();
        if can_auto_reply {
            self.recent_replies
                .retain(|r| now.saturating_duration_since(r.dispatched) < REPLY_GUARD);
            // A read can split a loopback reply. Match its exact suffix
            // using only post-dispatch RX. Never suppress a packet that
            // also contains unrelated bytes.
            let echo = self.recent_replies.iter().position(|r| {
                bytes.len() <= r.wire.len() && self.stream.ends_with_since(r.rx_start, &r.wire)
            });
            if let Some(i) = echo {
                self.recent_replies.remove(i);
            }
            for rule in &self.auto_reply_rules {
                if !rule.enabled {
                    continue;
                }
                let Some(matcher) = self.auto_reply_matchers.get_mut(&rule.id) else {
                    continue;
                };
                if !matcher.find_new_match(&self.stream) || echo.is_some() {
                    continue;
                }
                // A long delay must not consume the echo guard before the
                // bytes even reach the link. Keep one pending send per rule.
                if self
                    .pending_replies
                    .iter()
                    .any(|p| p.rule_snapshot.id == rule.id)
                    || self
                        .auto_reply_cooldowns
                        .get(&rule.id)
                        .is_some_and(|last| now.saturating_duration_since(*last) < REPLY_GUARD)
                {
                    continue;
                }
                let Ok(wire_bytes) = codec::encode(
                    &rule.reply_payload,
                    rule.reply_mode,
                    rule.reply_checksum,
                    rule.reply_ending,
                ) else {
                    continue;
                };
                if rule.delay_ms == 0 {
                    immediate.push(ReadyAutoReply {
                        rule_id: rule.id.clone(),
                        wire_bytes,
                    });
                } else {
                    self.pending_replies.push(PendingAutoReply {
                        due_at: now + Duration::from_millis(rule.delay_ms),
                        generation,
                        rule_snapshot: rule.clone(),
                        wire_bytes,
                    });
                }
            }
        }

        self.guard_replies(&immediate, now);
        (immediate, sequence_matched)
    }
}

fn init_step_statuses(steps: &[SequenceStep]) -> HashMap<String, StepRunResult> {
    steps
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                StepRunResult {
                    status: StepRunStatus::Idle,
                    detail: None,
                },
            )
        })
        .collect()
}

fn sleep_abortable(
    ms: u64,
    cancel: &AtomicBool,
    pair: &(Mutex<RxAutomationEngine>, Condvar),
) -> bool {
    if ms == 0 {
        return !cancel.load(Ordering::Acquire);
    }
    let deadline = Instant::now() + Duration::from_millis(ms);
    let Ok(mut guard) = pair.0.lock() else {
        return false;
    };
    while !cancel.load(Ordering::Acquire) {
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        let wait = deadline.saturating_duration_since(now);
        let Ok((next, _)) = pair.1.wait_timeout(guard, wait) else {
            return false;
        };
        guard = next;
    }
    false
}

pub fn run_sequence_loop<F, E>(
    sequence: CommandSequence,
    pair: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    cancel: Arc<AtomicBool>,
    mut send_bytes: F,
    mut emit_state: E,
) where
    F: FnMut(Vec<u8>) -> Result<(), String>,
    E: FnMut(bool, SequenceRunState),
{
    let enabled_steps: Vec<SequenceStep> = sequence
        .steps
        .iter()
        .filter(|s| s.enabled)
        .cloned()
        .collect();
    if enabled_steps.is_empty() {
        return;
    }

    let total_loops = sequence.loops;
    let mut pass_count = 0u64;
    let mut fail_count = 0u64;
    let mut current_loop = 0u32;
    let mut statuses = init_step_statuses(&sequence.steps);
    let mut aborted_on_fail = false;

    while !cancel.load(Ordering::Acquire) && (total_loops == 0 || current_loop < total_loops) {
        current_loop = current_loop.saturating_add(1);
        statuses = init_step_statuses(&sequence.steps);

        for step in &enabled_steps {
            if cancel.load(Ordering::Acquire) {
                break;
            }
            let loop_label = if total_loops > 0 {
                format!("执行中 · 第 {current_loop}/{total_loops} 轮")
            } else {
                format!("执行中 · 第 {current_loop} 轮")
            };
            statuses.insert(
                step.id.clone(),
                StepRunResult {
                    status: StepRunStatus::Running,
                    detail: None,
                },
            );
            emit_state(
                true,
                SequenceRunState {
                    sequence_id: sequence.id.clone(),
                    current_loop,
                    total_loops,
                    pass_count,
                    fail_count,
                    step_statuses: statuses.clone(),
                    summary: loop_label.clone(),
                },
            );

            let (ok, detail) = execute_sequence_step(step, &pair, &cancel, &mut send_bytes);
            if cancel.load(Ordering::Acquire) {
                statuses.insert(
                    step.id.clone(),
                    StepRunResult {
                        status: StepRunStatus::Idle,
                        detail: Some("已停止".into()),
                    },
                );
                break;
            }
            if ok {
                pass_count += 1;
                statuses.insert(
                    step.id.clone(),
                    StepRunResult {
                        status: StepRunStatus::Pass,
                        detail: Some(detail),
                    },
                );
            } else {
                fail_count += 1;
                statuses.insert(
                    step.id.clone(),
                    StepRunResult {
                        status: StepRunStatus::Fail,
                        detail: Some(detail),
                    },
                );
            }
            emit_state(
                true,
                SequenceRunState {
                    sequence_id: sequence.id.clone(),
                    current_loop,
                    total_loops,
                    pass_count,
                    fail_count,
                    step_statuses: statuses.clone(),
                    summary: loop_label,
                },
            );

            if !ok && sequence.stop_on_fail {
                aborted_on_fail = true;
                break;
            }
            if step.delay_ms > 0 && !sleep_abortable(step.delay_ms, &cancel, &pair) {
                break;
            }
        }

        if aborted_on_fail {
            break;
        }
    }

    if let Ok(mut guard) = pair.0.lock() {
        if guard.superseded(&cancel) {
            return;
        }
        guard.clear_sequence_cancel_if_same(&cancel);
    }

    let final_summary = if cancel.load(Ordering::Acquire) {
        "已停止".to_string()
    } else if aborted_on_fail {
        format!("第 {current_loop} 轮失败中止")
    } else {
        format!("完成 {current_loop} 轮（✓ {pass_count} / ✗ {fail_count}）")
    };

    emit_state(
        false,
        SequenceRunState {
            sequence_id: sequence.id,
            current_loop,
            total_loops,
            pass_count,
            fail_count,
            step_statuses: statuses,
            summary: final_summary,
        },
    );
}

fn execute_sequence_step<F>(
    step: &SequenceStep,
    pair: &(Mutex<RxAutomationEngine>, Condvar),
    cancel: &AtomicBool,
    send_bytes: &mut F,
) -> (bool, String)
where
    F: FnMut(Vec<u8>) -> Result<(), String>,
{
    let wire = match codec::encode(&step.payload, step.mode, step.checksum, step.ending) {
        Ok(bytes) => bytes,
        Err(err) => return (false, err),
    };

    if cancel.load(Ordering::Acquire) {
        return (false, "已停止".into());
    }
    let has_expect = !step.expect_pattern.trim().is_empty();
    if !has_expect {
        return match send_bytes(wire) {
            Ok(()) => (true, "已发送".into()),
            Err(err) => (false, format!("发送失败：{err}")),
        };
    }

    let timeout_ms = step.timeout_ms.clamp(50, 3_600_000);
    let timeout = Duration::from_millis(timeout_ms);
    let start = {
        let Ok(mut guard) = pair.0.lock() else {
            return (false, "引擎锁异常".into());
        };
        if cancel.load(Ordering::Acquire) || guard.superseded(cancel) {
            return (false, "已停止".into());
        }
        match guard.arm_waiter(&step.expect_mode, &step.expect_pattern, Some(timeout)) {
            Ok(start) => start,
            Err(err) => return (false, err),
        }
    };
    let deadline = start + timeout;

    if let Err(err) = send_bytes(wire) {
        if let Ok(mut guard) = pair.0.lock()
            && !guard.superseded(cancel)
        {
            guard.clear_sequence_waiter();
        }
        return (false, format!("发送失败：{err}"));
    }

    let Ok(mut guard) = pair.0.lock() else {
        return (false, "引擎锁异常".into());
    };
    while !cancel.load(Ordering::Acquire) {
        if let Some(matched) = guard.matched_at() {
            guard.clear_sequence_waiter();
            let elapsed = matched.saturating_duration_since(start).as_millis().max(1);
            return (true, format!("{elapsed}ms"));
        }
        let now = Instant::now();
        if now >= deadline {
            guard.clear_sequence_waiter();
            return (false, format!("超时 {timeout_ms}ms"));
        }
        let wait = deadline.saturating_duration_since(now);
        let Ok((next, _)) = pair.1.wait_timeout(guard, wait) else {
            return (false, "等待异常".into());
        };
        guard = next;
    }
    if !guard.superseded(cancel) {
        guard.clear_sequence_waiter();
    }
    (false, "已停止".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rule(id: &str, delay_ms: u64) -> AutoReplyRule {
        AutoReplyRule {
            id: id.into(),
            name: "AT".into(),
            enabled: true,
            match_mode: "text".into(),
            match_pattern: "AT".into(),
            reply_payload: "OK".into(),
            reply_mode: 'T',
            reply_checksum: 'N',
            reply_ending: 1,
            delay_ms,
        }
    }

    #[test]
    fn auto_reply_dispatches_immediate_and_delayed_and_respects_rule_cancellation() {
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![sample_rule("r0", 0)]);
        engine.on_connect_opened(1, false);
        engine.set_auto_reply_enabled(true);

        let t0 = Instant::now();
        let (imm1, _) = engine.ingest_rx(1, b"A", t0);
        assert!(imm1.is_empty());
        let (imm2, _) = engine.ingest_rx(1, b"T", t0);
        assert_eq!(imm2.len(), 1);
        assert_eq!(imm2[0].wire_bytes, b"OK\r\n");

        // Cooldown blocks immediate second hit within 40ms
        let (imm3, _) = engine.ingest_rx(1, b"AT", t0 + Duration::from_millis(10));
        assert!(imm3.is_empty());
        let (imm4, _) = engine.ingest_rx(1, b"AT", t0 + Duration::from_millis(50));
        assert_eq!(imm4.len(), 1);

        // Delayed rule queues and cancels when rule is disabled
        let delayed = sample_rule("r-delay", 100);
        engine.set_auto_reply_rules(vec![delayed.clone()]);
        let (imm5, _) = engine.ingest_rx(1, b"AT", t0 + Duration::from_millis(200));
        assert!(imm5.is_empty());
        assert!(
            engine
                .take_due_replies(1, t0 + Duration::from_millis(250))
                .is_empty()
        );
        let mut disabled = delayed;
        disabled.enabled = false;
        engine.set_auto_reply_rules(vec![disabled]);
        assert!(
            engine
                .take_due_replies(1, t0 + Duration::from_millis(400))
                .is_empty()
        );
    }

    #[test]
    fn delayed_echo_does_not_rearm_itself_or_chain_to_a_second_rule() {
        let mut ping = sample_rule("ping", 100);
        ping.reply_payload = "AT OK".into();
        let mut pong = sample_rule("pong", 0);
        pong.match_pattern = "OK".into();
        pong.reply_payload = "AT".into();
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![ping, pong]);
        engine.on_connect_opened(5, false);
        engine.set_auto_reply_enabled(true);
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert!(engine.ingest_rx(5, b"AT", at(0)).0.is_empty());
        assert!(engine.take_due_replies(5, at(99)).is_empty());
        // A late pump tick must not queue a second reply or let a stale
        // generation take the new connection's response.
        engine.ingest_rx(5, b"AT", at(110));
        assert!(engine.take_due_replies(4, at(120)).is_empty());
        let ready = engine.take_due_replies(5, at(120));
        assert_eq!(ready.len(), 1);
        assert!(engine.hits().is_empty());
        assert_eq!(engine.record_hit(&ready[0].rule_id)["ping"], 1);
        engine.arm_sequence_waiter("text", "AT OK").unwrap();
        let (echo, matched) = engine.ingest_rx(5, &ready[0].wire_bytes, at(125));
        assert!(echo.is_empty() && matched);
        engine.ingest_rx(5, b"AT", at(135));
        assert!(engine.take_due_replies(5, at(300)).is_empty());
        assert_eq!(engine.ingest_rx(5, b"OK", at(310)).0.len(), 1);
        assert!(engine.reset_hits().is_empty());
    }

    #[test]
    fn split_echo_cannot_trigger_another_rule_or_consume_unrelated_requests() {
        let mut ping = sample_rule("ping", 0);
        ping.reply_payload = "PONG".into();
        ping.reply_ending = 0;
        let mut other = sample_rule("other", 50);
        other.match_pattern = "PONG".into();
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![ping, other]);
        engine.on_connect_opened(3, false);
        engine.set_auto_reply_enabled(true);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let immediate = engine.ingest_rx(3, b"AT", at(0)).0;
        assert_eq!(immediate[0].wire_bytes, b"PONG");
        engine.arm_sequence_waiter("hex", "50 4F 4E 47").unwrap();
        assert!(!engine.ingest_rx(3, b"PO", at(1)).1);
        assert!(engine.ingest_rx(3, b"NG", at(2)).1);
        assert!(engine.take_due_replies(3, at(80)).is_empty());
        assert_eq!(engine.ingest_rx(3, b"AT", at(90)).0.len(), 1);
        engine.ingest_rx(3, b"REAL PONG", at(100));
        let ready = engine.take_due_replies(3, at(150));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].rule_id, "other");
    }

    #[test]
    fn changing_rules_or_sessions_invalidates_partial_and_pending_replies() {
        let keep = sample_rule("keep", 100);
        let mut other = sample_rule("other", 100);
        let mut engine =
            RxAutomationEngine::new(TextEncoding::Utf8, vec![keep.clone(), other.clone()]);
        engine.on_connect_opened(3, false);
        engine.set_auto_reply_enabled(true);
        let now = Instant::now();
        let due = now + Duration::from_millis(100);
        engine.ingest_rx(3, b"A", now);
        other.reply_payload = "CHANGED".into();
        engine.set_auto_reply_rules(vec![other.clone(), keep.clone()]);
        engine.ingest_rx(3, b"T", now);
        let replies = engine.take_due_replies(3, due);
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].rule_id, "keep");
        engine.record_hit("keep");
        engine.ingest_rx(3, b"AT", due + REPLY_GUARD);
        other.delay_ms = 0;
        engine.set_auto_reply_rules(vec![other]);
        assert!(engine.hits().is_empty());
        assert!(
            engine
                .take_due_replies(3, due + Duration::from_secs(1))
                .is_empty()
        );
        engine.on_disconnect();
        engine.on_connect_opened(4, false);
        assert!(engine.ingest_rx(3, b"AT", due).0.is_empty());
        assert_eq!(engine.ingest_rx(4, b"AT", due).0.len(), 1);

        for change in 0..4 {
            engine.set_auto_reply_enabled(true);
            engine.set_auto_reply_rules(vec![keep.clone()]);
            engine.ingest_rx(4, b"AT", now);
            match change {
                0 => engine.set_auto_reply_enabled(false),
                1 => {
                    engine.set_file_sending(true);
                    engine.set_file_sending(false);
                }
                2 => engine.set_encoding(TextEncoding::Gb18030),
                _ => engine.on_disconnect(),
            }
            assert!(engine.take_due_replies(4, due).is_empty());
        }
    }

    #[test]
    fn stale_sequence_cleanup_and_late_rx_cannot_affect_a_new_waiter() {
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![]);
        engine.on_connect_opened(1, false);
        let old = Arc::new(AtomicBool::new(false));
        engine.register_sequence_cancel(old.clone());
        engine.register_sequence_cancel(Arc::new(AtomicBool::new(false)));
        assert!(old.load(Ordering::Acquire));
        let timeout = Duration::from_millis(50);
        let start = engine.arm_waiter("text", "OK", Some(timeout)).unwrap();
        engine.clear_sequence_cancel_if_same(&old);
        assert!(engine.ingest_rx(1, b"OK", start + timeout).1);
        assert_eq!(engine.matched_at(), Some(start + timeout));
        let deadline = engine.arm_waiter("text", "OK", Some(timeout)).unwrap() + timeout;
        assert!(
            !engine
                .ingest_rx(1, b"OK", deadline + Duration::from_millis(1))
                .1
        );
    }

    #[test]
    fn step_timing_uses_the_first_matching_rx_instead_of_the_thread_wakeup() {
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![]);
        engine.on_connect_opened(1, false);
        let pair = (Mutex::new(engine), Condvar::new());
        let mut step = crate::settings::default_sequences()
            .remove(0)
            .steps
            .remove(0);
        step.expect_pattern = "OK".into();
        step.expect_mode = "text".into();
        step.timeout_ms = 200;
        let mut send = |_: Vec<u8>| {
            let mut guard = pair.0.lock().unwrap();
            let deadline = guard.sequence_waiter.as_ref().unwrap().deadline.unwrap();
            assert!(
                guard
                    .ingest_rx(1, b"OK", deadline - Duration::from_millis(70))
                    .1
            );
            assert!(!guard.ingest_rx(1, b"OK", deadline).1);
            Ok(())
        };
        let result = execute_sequence_step(&step, &pair, &AtomicBool::new(false), &mut send);
        assert_eq!(result, (true, "130ms".into()));
    }

    #[test]
    fn sequence_counts_only_enabled_steps_and_honors_failure_policy() {
        for stop_on_fail in [true, false] {
            let mut seq = crate::settings::default_sequences().remove(0);
            seq.stop_on_fail = stop_on_fail;
            seq.loops = 2;
            let mut step = seq.steps.remove(0);
            seq.steps[0].enabled = false;
            step.delay_ms = 0;
            for (id, mode, expect) in [
                ("fire", "text", ""),
                ("text", "text", "HELLO"),
                ("regex", "regex", "HE[L]+O"),
                ("timeout", "hex", "01 FF"),
            ] {
                step.id = id.into();
                step.timeout_ms = if id == "timeout" { 50 } else { 1000 };
                step.expect_mode = mode.into();
                step.expect_pattern = expect.into();
                seq.steps.push(step.clone());
            }
            let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![]);
            engine.on_connect_opened(1, false);
            let pair = Arc::new((Mutex::new(engine), Condvar::new()));
            let mut result = None;
            run_sequence_loop(
                seq,
                pair.clone(),
                Arc::new(AtomicBool::new(false)),
                |_| {
                    let mut engine = pair.0.lock().unwrap();
                    for chunk in [b"HE".as_slice(), b"LLO"] {
                        engine.ingest_rx(1, chunk, Instant::now());
                    }
                    Ok(())
                },
                |running, state| {
                    if !running {
                        result = Some(state)
                    }
                },
            );
            let result = result.unwrap();
            let loops = if stop_on_fail { 1 } else { 2 };
            assert_eq!(result.current_loop, loops);
            assert_eq!(result.pass_count, u64::from(loops) * 3);
            assert_eq!(result.fail_count, u64::from(loops));
            assert_eq!(result.step_statuses["step-2"].status, StepRunStatus::Idle);
            assert_eq!(
                result.step_statuses["timeout"].detail.as_deref(),
                Some("超时 50ms")
            );
        }
    }

    #[test]
    fn stopping_an_infinite_sequence_clears_running_step_without_counting_it() {
        let mut seq = crate::settings::default_sequences().remove(0);
        seq.loops = 0;
        seq.steps[0].timeout_ms = 3_600_000;
        let mut engine = RxAutomationEngine::new(TextEncoding::Utf8, vec![]);
        engine.on_connect_opened(1, false);
        let cancel = Arc::new(AtomicBool::new(false));
        engine.register_sequence_cancel(cancel.clone());
        let pair = Arc::new((Mutex::new(engine), Condvar::new()));
        let mut result = None;
        run_sequence_loop(
            seq,
            pair.clone(),
            cancel,
            |_| {
                pair.0.lock().unwrap().cancel_sequence();
                Ok(())
            },
            |running, state| {
                if !running {
                    result = Some(state)
                }
            },
        );
        let result = result.unwrap();
        assert_eq!(result.summary, "已停止");
        assert_eq!(result.pass_count + result.fail_count, 0);
        assert_eq!(result.step_statuses["step-1"].status, StepRunStatus::Idle);
        assert!(
            !pair
                .0
                .lock()
                .unwrap()
                .ingest_rx(1, b"AT+CHECK", Instant::now())
                .1
        );
    }

    #[test]
    fn sequence_runner_executes_fire_only_and_expect_steps() {
        let pair = Arc::new((
            Mutex::new(RxAutomationEngine::new(TextEncoding::Utf8, Vec::new())),
            Condvar::new(),
        ));
        pair.0.lock().unwrap().on_connect_opened(1, false);
        let cancel = Arc::new(AtomicBool::new(false));

        let seq = CommandSequence {
            id: "seq-1".into(),
            name: "test".into(),
            loops: 1,
            stop_on_fail: true,
            steps: vec![
                SequenceStep {
                    id: "s1".into(),
                    name: "fire".into(),
                    enabled: true,
                    payload: "PING".into(),
                    mode: 'T',
                    checksum: 'N',
                    ending: 0,
                    delay_ms: 0,
                    expect_mode: "text".into(),
                    expect_pattern: String::new(),
                    timeout_ms: 200,
                },
                SequenceStep {
                    id: "s2".into(),
                    name: "expect".into(),
                    enabled: true,
                    payload: "AT".into(),
                    mode: 'T',
                    checksum: 'N',
                    ending: 0,
                    delay_ms: 0,
                    expect_mode: "regex".into(),
                    expect_pattern: r"\bOK\b".into(),
                    timeout_ms: 500,
                },
            ],
        };

        let rx_pair = pair.clone();
        let mut sent = Vec::new();
        let mut states = Vec::new();
        run_sequence_loop(
            seq,
            pair,
            cancel,
            |bytes| {
                sent.push(bytes.clone());
                if bytes == b"AT" {
                    let mut guard = rx_pair.0.lock().unwrap();
                    let (_, matched) = guard.ingest_rx(1, b"OK", Instant::now());
                    if matched {
                        rx_pair.1.notify_all();
                    }
                }
                Ok(())
            },
            |running, state| states.push((running, state)),
        );

        assert_eq!(sent, vec![b"PING".to_vec(), b"AT".to_vec()]);
        let (final_running, final_state) = states.last().unwrap();
        assert!(!final_running);
        assert_eq!(final_state.pass_count, 2);
        assert_eq!(final_state.fail_count, 0);
        assert_eq!(final_state.step_statuses["s1"].status, StepRunStatus::Pass);
        assert_eq!(final_state.step_statuses["s2"].status, StepRunStatus::Pass);
    }
}
