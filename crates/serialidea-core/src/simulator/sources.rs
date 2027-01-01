//! Timed sources share the regular RX queue and the serial worker's polling
//! clock. A delayed reader gets one unit of work at a time, never a backlog.

use super::{Device, VirtualPort};
use std::{
    collections::VecDeque,
    io,
    time::{Duration, Instant},
};

// "温度=25.6℃ 湿度=60%\r\n" in GBK. Split both 温 and 度, even if a caller
// reads with a large buffer or the process was suspended between polls.
const GBK: &[&[u8]] = &[
    b"\xCE",
    b"\xC2\xB6",
    b"\xC8=25.6\xA1\xE6 \xCA\xAA\xB6\xC8=60%\r\n",
];
const NOISE: &[&[u8]] = &[
    b"\x00\xFF\xFE\x80\xC0\xAF\xED\xA0\x80\xF5\xFF\x1B\x00\r\n",
    b"\x01\x03\x02\x00\x64\x00\x00", // bad RTU CRC
    b"\x00\x00\xC0\x7F\x00\x00\x80\xFF\x00\x00\x80\x7F", // NaN, -Inf, JustFloat tail
    b"\xAA\x55\xFF\xFF\x00\x7F\x81\x30\x81\x00\xE4\xB8", // truncated sequences
];
const SAMPLE: &[u8] = include_bytes!("../../../../tests/fixtures/sim-replay.bin");

const LATENCY: Duration = Duration::from_millis(250);
const DROP_AFTER: Duration = Duration::from_millis(1200);
const OFFLINE: Duration = Duration::from_millis(400);
const FAILED_OPENS: u8 = 2;
const MAX_PINGS: usize = 32;

/// The fault script belongs to the device: re-opening must not restart the
/// first disconnect forever. A manual unplug/replug re-arms the script.
#[derive(Default)]
pub(super) struct Fault {
    dropped: Option<Instant>,
    failures: u8,
    pings: VecDeque<Instant>,
}

impl Fault {
    pub(super) fn present(&self) -> bool {
        self.dropped.is_none_or(|time| time.elapsed() >= OFFLINE)
    }

    pub(super) fn open(&mut self) -> Result<(), String> {
        if !self.present() {
            return Err("模拟设备暂时离线".into());
        }
        if self.dropped.is_some() && self.failures < FAILED_OPENS {
            self.failures += 1;
            return Err(format!("模拟重连失败 ({}/{FAILED_OPENS})", self.failures));
        }
        Ok(())
    }

    pub(super) fn ping(&mut self) -> io::Result<()> {
        if self.pings.len() >= MAX_PINGS {
            return Err(io::Error::other("模拟延迟应答队列已满"));
        }
        self.pings.push_back(Instant::now());
        Ok(())
    }
}

impl Device {
    pub(super) fn clear_output(&mut self) {
        self.fault.pings.clear();
        if let Some(slave) = self.modbus.as_mut() {
            slave.clear_request();
        }
    }

    fn poll_fault(&mut self, elapsed: Duration) -> io::Result<()> {
        if self.fault.dropped.is_none() && self.seq >= 2 && elapsed >= DROP_AFTER {
            self.fault.dropped = Some(Instant::now());
            // Invalidate this handle even if a caller still holds it while
            // another one reopens. Odd epochs are reserved for manual unplug.
            self.epoch = self.epoch.wrapping_add(2);
            self.busy = false;
            self.pending.clear();
            self.clear_output();
            return Err(io::Error::new(io::ErrorKind::NotConnected, "模拟链路掉线"));
        }
        if !self.pending.is_empty() {
            return Ok(());
        }
        if self
            .fault
            .pings
            .front()
            .is_some_and(|t| t.elapsed() >= LATENCY)
        {
            self.fault.pings.pop_front();
            return self.queue(b"PONG\r\n");
        }
        if self.fault.dropped.is_some() {
            if self.seq <= elapsed.as_secs() {
                self.seq = elapsed.as_secs() + 1;
                self.queue(b"FLAKY RECOVERED\r\n")?;
            }
        } else if self.seq == 0 {
            self.seq = 1;
            self.queue(b"FLAKY READY\r\n")?;
        } else if self.seq == 1 && elapsed >= LATENCY {
            self.seq = 2;
            self.queue(b"FLAKY DELAYED\r\n")?;
        }
        Ok(())
    }
}

impl VirtualPort {
    pub(super) fn generate_source(&self, d: &mut Device, elapsed: Duration) -> io::Result<()> {
        if self.name == "SIM:FLAKY" {
            return d.poll_fault(elapsed);
        }
        if !d.pending.is_empty() || elapsed < d.next {
            return Ok(());
        }
        let interval_ms = match self.name.as_str() {
            "SIM:GBK" | "SIM:NOISE" => {
                let chunks = if self.name == "SIM:GBK" { GBK } else { NOISE };
                let index = (d.seq % chunks.len() as u64) as usize;
                d.queue(chunks[index])?;
                d.seq += 1;
                if index + 1 == chunks.len() { 400 } else { 50 }
            }
            "SIM:BURST" => {
                for _ in 0..256 {
                    d.queue(
                        format!("BURST #{:08}  sample {:04}\r\n", d.seq, d.seq % 1000).as_bytes(),
                    )?;
                    d.seq += 1;
                }
                100
            }
            "SIM:LONG" => {
                // One line exceeding both the 4096-byte frame limit and
                // the 64 KiB analysis window, followed by a normal line.
                d.queue(format!("LONG #{:08} ", d.seq).as_bytes())?;
                d.pending.extend(std::iter::repeat_n(b'L', 64 * 1024));
                d.queue(b" END\r\nSHORT OK\r\n")?;
                d.seq += 1;
                1000
            }
            "SIM:REPLAY" => {
                let data = d.replay.as_deref().unwrap_or(SAMPLE);
                let start = d.generated as usize;
                if start == data.len() {
                    return Ok(());
                }
                // One 20 ms slice at the selected line rate, capped at one
                // serial read. Partial reads drain the queue before advancing.
                let per_second = self.baud / u32::from(self.bits_per_byte());
                let chunk = (per_second / 50).clamp(1, 4096) as usize;
                let end = (start + chunk).min(data.len());
                d.pending.extend(&data[start..end]);
                d.generated = end as u64;
                20
            }
            _ => return Ok(()),
        };
        d.next = elapsed + Duration::from_millis(interval_ms);
        Ok(())
    }
}
