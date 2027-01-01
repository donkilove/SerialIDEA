//! A virtual driver, below the regular assembler, event pump and automation engine.
//! Each bus owns its unplug state and RX queues. No OS ports are opened by default.
//!
//! SIM:MODBUS is an RTU slave at address 1. SIM:GBK splits Chinese characters
//! across reads. SIM:NOISE and SIM:REPLAY are binary RX sources. SIM:BURST and
//! SIM:LONG exercise frame and history limits. SIM:FLAKY exercises reconnects.

mod modbus;
mod sources;
#[cfg(test)]
mod tests;

use crate::link::{self, Config, PortInfo};
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const STANDARD_PORT_COUNT: usize = 5;
const PORTS: [(&str, &str); 12] = [
    ("SIM:WAVE", "三通道波形 · 50 Hz"),
    ("SIM:FAST", "高速日志 · 按波特率"),
    ("SIM:AT", "AT 握手 · 每秒一次"),
    ("SIM:LOOP", "字节回环 · 原样返回"),
    ("SIM:FLOAT", "JustFloat · 50 Hz"),
    ("SIM:MODBUS", "Modbus RTU · 从站 01"),
    ("SIM:GBK", "GBK 中文 · 跨包接收"),
    ("SIM:NOISE", "异常二进制 · 非法编码与坏帧"),
    ("SIM:BURST", "突发日志 · 每批 256 行"),
    ("SIM:FLAKY", "延迟掉线 · 重试两次失败后恢复"),
    ("SIM:LONG", "超长文本 · 64 KiB 跨帧"),
    ("SIM:REPLAY", "原始 RX 回放 · 单次播放"),
];
const MAX_PENDING: usize = 1024 * 1024;

/// Identical sample sequence for deterministic screenshots and real-time virtual ports.
pub fn wave_sample(index: u64) -> [f32; 3] {
    let x = (index % 1000) as f32 * std::f32::consts::TAU / 1000.0;
    [
        24.0 + 3.6 * (x * 11.0).sin() + 0.65 * (x * 33.0).sin(),
        17.0 + 2.4 * (x * 17.0 + 1.0).sin(),
        10.0 + 1.7 * (x * 6.0).cos() + 0.3 * (x * 52.0).sin(),
    ]
}

#[derive(Default)]
struct Device {
    // Even = present. Any change invalidates handles, including rapid out/in.
    epoch: u64,
    busy: bool,
    pending: VecDeque<u8>,
    // Both read() and bytes_to_read() may advance the same RX source.
    seq: u64,
    generated: u64,
    next: Duration,
    // Persistent bus state survives a handle close. Each device only uses
    // the state for its own profile. No per-open copy of the capture is made.
    replay: Option<Box<[u8]>>,
    fault: sources::Fault,
    modbus: Option<Box<modbus::Slave>>,
}

impl Device {
    fn queue(&mut self, data: &[u8]) -> io::Result<()> {
        if data.len() > MAX_PENDING.saturating_sub(self.pending.len()) {
            return Err(io::Error::other("模拟设备接收缓冲已满"));
        }
        self.pending.extend(data);
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct Simulator {
    devices: [Arc<Mutex<Device>>; PORTS.len()],
    hardware: bool,
}

impl Simulator {
    /// Maximum raw RX capture. File readers can take this many bytes plus
    /// one to detect oversize inputs without allocating for an entire file.
    pub const MAX_REPLAY_BYTES: usize = 8 * 1024 * 1024;

    /// Device names remain available even after a simulated hot-unplug.
    pub fn names() -> impl Iterator<Item = &'static str> {
        PORTS.iter().map(|(name, _)| *name)
    }

    /// The original five devices in tab order for `--simulate=all`.
    pub fn standard_names() -> impl Iterator<Item = &'static str> {
        Self::names().take(STANDARD_PORT_COUNT)
    }

    /// Install a raw RX .bin capture for SIM:REPLAY on this bus. The default
    /// is a built-in fixture. Every open replays once from byte zero and then
    /// idles. A failed replacement leaves the previous capture intact.
    pub fn set_replay_bytes(&self, bytes: impl AsRef<[u8]>) -> Result<(), String> {
        let bytes = bytes.as_ref();
        if !(1..=Self::MAX_REPLAY_BYTES).contains(&bytes.len()) {
            return Err(format!(
                "回放数据长度应为 1 至 {} 字节",
                Self::MAX_REPLAY_BYTES
            ));
        }
        let mut d = self
            .device("SIM:REPLAY")?
            .lock()
            .map_err(|_| "模拟设备锁异常")?;
        if d.busy {
            return Err("请先关闭 SIM:REPLAY 再更换回放数据".into());
        }
        d.replay = Some(bytes.into());
        Ok(())
    }

    /// Explicit opt-in for an interactive workbench. Automated runs use Default.
    pub fn alongside_hardware() -> Self {
        Self {
            hardware: true,
            ..Self::default()
        }
    }

    pub fn ports(&self) -> Vec<PortInfo> {
        let mut ports = if self.hardware {
            link::list_ports()
        } else {
            Vec::new()
        };
        ports.extend(self.virtual_ports());
        ports
    }

    pub fn virtual_ports(&self) -> Vec<PortInfo> {
        PORTS
            .iter()
            .filter(|(name, _)| self.online(name))
            .map(|(name, desc)| PortInfo {
                name: name.to_string(),
                description: desc.to_string(),
            })
            .collect()
    }

    pub(crate) fn isolated(&self) -> bool {
        !self.hardware
    }

    pub(crate) fn routes(&self, name: &str) -> bool {
        !self.hardware || name.starts_with("SIM:")
    }

    fn device(&self, name: &str) -> Result<&Arc<Mutex<Device>>, String> {
        let index = PORTS
            .iter()
            .position(|(n, _)| *n == name)
            .ok_or_else(|| format!("模拟总线上没有设备 {name}"))?;
        Ok(&self.devices[index])
    }

    pub fn online(&self, name: &str) -> bool {
        self.device(name).is_ok_and(|dev| {
            dev.lock()
                .is_ok_and(|d| d.epoch % 2 == 0 && d.fault.present())
        })
    }

    pub fn set_online(&self, name: &str, present: bool) -> Result<(), String> {
        let mut d = self.device(name)?.lock().map_err(|_| "模拟设备锁异常")?;
        if (d.epoch % 2 == 0) != present {
            d.epoch = d.epoch.wrapping_add(1);
            d.busy = false;
            d.pending.clear();
            d.fault = sources::Fault::default();
            d.modbus = None;
        }
        Ok(())
    }

    /// Inject raw RX bytes into an open virtual port, including binary fixtures.
    pub fn inject(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let mut d = self.device(name)?.lock().map_err(|_| "模拟设备锁异常")?;
        if !d.busy {
            return Err("请先打开模拟设备".into());
        }
        d.queue(bytes).map_err(|e| e.to_string())
    }

    pub(crate) fn open(
        &self,
        cfg: &Config,
        bits: DataBits,
        stop: StopBits,
        parity: Parity,
        flow: FlowControl,
        timeout: Duration,
    ) -> Result<Box<dyn SerialPort>, String> {
        let device = self.device(&cfg.port)?.clone();
        let epoch = {
            let mut d = device.lock().map_err(|_| "模拟设备锁异常")?;
            if d.epoch % 2 == 1 {
                return Err("模拟设备已拔出".into());
            }
            if d.busy {
                return Err("模拟设备正被其他会话使用".into());
            }
            if cfg.port == "SIM:FLAKY" {
                d.fault.open()?;
            }
            d.busy = true;
            d.seq = 0;
            d.generated = 0;
            d.next = Duration::ZERO;
            d.epoch
        };
        Ok(Box::new(VirtualPort {
            name: cfg.port.clone(),
            baud: cfg.baud,
            bits,
            stop,
            parity,
            flow,
            timeout,
            device,
            epoch,
            start: Instant::now(),
            dtr: false,
            rts: false,
        }))
    }
}

struct VirtualPort {
    name: String,
    baud: u32,
    bits: DataBits,
    stop: StopBits,
    parity: Parity,
    flow: FlowControl,
    timeout: Duration,
    device: Arc<Mutex<Device>>,
    epoch: u64,
    start: Instant,
    dtr: bool,
    rts: bool,
}

impl Drop for VirtualPort {
    fn drop(&mut self) {
        if let Ok(mut d) = self.device.lock()
            && self.epoch == d.epoch
        {
            d.busy = false;
            d.pending.clear();
            d.clear_output();
        }
    }
}

impl VirtualPort {
    fn bits_per_byte(&self) -> u8 {
        1 + u8::from(self.bits) + u8::from(self.stop) + u8::from(self.parity != Parity::None)
    }

    fn generate(&self, device: &mut Device) -> io::Result<()> {
        let elapsed = self.start.elapsed();
        match self.name.as_str() {
            "SIM:FAST" => {
                let bits = self.bits_per_byte();
                let target =
                    (elapsed.as_secs_f64() * f64::from(self.baud) / f64::from(bits)) as u64;
                // Pace against the clock, not the number of read calls. Bound each burst.
                while device.generated < target && device.pending.len() < 4096 {
                    let status = match device.seq % 31 {
                        5 => "WARN",
                        17 => "ERROR",
                        _ => "OK",
                    };
                    let line = format!(
                        "#{:08}  {status:<5}  sensor {:04}  load {:02}%\r\n",
                        device.seq,
                        1200 + device.seq % 781,
                        10 + device.seq % 85
                    );
                    device.queue(line.as_bytes())?;
                    device.seq += 1;
                    device.generated += line.len() as u64;
                }
            }
            "SIM:WAVE" | "SIM:FLOAT" => {
                let n = (elapsed.as_millis() / 20) as u64;
                while device.seq <= n && device.pending.len() < 4096 {
                    let [a, b, c] = wave_sample(device.seq);
                    if self.name == "SIM:FLOAT" {
                        for v in [a, b, c, f32::INFINITY] {
                            device.queue(&v.to_le_bytes())?;
                        }
                    } else {
                        device.queue(format!("CH1={a:.2},CH2={b:.2},CH3={c:.2}\r\n").as_bytes())?;
                    }
                    device.seq += 1;
                }
            }
            "SIM:AT" if device.seq <= elapsed.as_secs() => {
                device.seq = elapsed.as_secs() + 1;
                device.queue(b"AT\r\n")?;
            }
            _ => self.generate_source(device, elapsed)?,
        }
        Ok(())
    }

    fn check(&self, d: &Device) -> io::Result<()> {
        if self.epoch != d.epoch {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "模拟设备已拔出",
            ));
        }
        Ok(())
    }
}

impl Read for VirtualPort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        {
            let mut d = self
                .device
                .lock()
                .map_err(|_| io::Error::other("模拟设备锁异常"))?;
            self.check(&d)?;
            self.generate(&mut d)?;
            let n = buf.len().min(d.pending.len());
            if n > 0 {
                for (dst, src) in buf.iter_mut().zip(d.pending.drain(..n)) {
                    *dst = src;
                }
                return Ok(n);
            }
        }
        thread::sleep(self.timeout);
        Err(io::ErrorKind::TimedOut.into())
    }
}

impl Write for VirtualPort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut d = self
            .device
            .lock()
            .map_err(|_| io::Error::other("模拟设备锁异常"))?;
        self.check(&d)?;
        match (self.name.as_str(), bytes.trim_ascii()) {
            ("SIM:LOOP", _) => d.queue(bytes)?,
            ("SIM:MODBUS", _) => d.receive_rtu(bytes)?,
            (
                "SIM:FLOAT" | "SIM:GBK" | "SIM:NOISE" | "SIM:BURST" | "SIM:LONG" | "SIM:REPLAY",
                _,
            ) => {}
            ("SIM:FLAKY", b"PING") => d.fault.ping()?,
            ("SIM:FLAKY", _) => {}
            (_, b"AT" | b"AT+RST") => d.queue(b"OK\r\n")?,
            (_, b"AT+VERSION?" | b"AT+GMR") => {
                d.queue(b"+VERSION: SerialIDEA SIM 1.0\r\nOK\r\n")?
            }
            (_, b"PING") => d.queue(b"PONG\r\n")?,
            _ => {}
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SerialPort for VirtualPort {
    fn name(&self) -> Option<String> {
        Some(self.name.clone())
    }
    fn baud_rate(&self) -> serialport::Result<u32> {
        Ok(self.baud)
    }
    fn data_bits(&self) -> serialport::Result<DataBits> {
        Ok(self.bits)
    }
    fn stop_bits(&self) -> serialport::Result<StopBits> {
        Ok(self.stop)
    }
    fn flow_control(&self) -> serialport::Result<FlowControl> {
        Ok(self.flow)
    }
    fn parity(&self) -> serialport::Result<Parity> {
        Ok(self.parity)
    }
    fn timeout(&self) -> Duration {
        self.timeout
    }
    fn set_baud_rate(&mut self, b: u32) -> serialport::Result<()> {
        self.baud = b;
        Ok(())
    }
    fn set_data_bits(&mut self, b: DataBits) -> serialport::Result<()> {
        self.bits = b;
        Ok(())
    }
    fn set_flow_control(&mut self, f: FlowControl) -> serialport::Result<()> {
        self.flow = f;
        Ok(())
    }
    fn set_parity(&mut self, p: Parity) -> serialport::Result<()> {
        self.parity = p;
        Ok(())
    }
    fn set_stop_bits(&mut self, s: StopBits) -> serialport::Result<()> {
        self.stop = s;
        Ok(())
    }
    fn set_timeout(&mut self, t: Duration) -> serialport::Result<()> {
        self.timeout = t;
        Ok(())
    }
    fn write_request_to_send(&mut self, on: bool) -> serialport::Result<()> {
        self.rts = on;
        Ok(())
    }
    fn write_data_terminal_ready(&mut self, on: bool) -> serialport::Result<()> {
        self.dtr = on;
        Ok(())
    }
    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        Ok(self.rts || self.flow == FlowControl::Hardware)
    }
    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        Ok(self.dtr)
    }
    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        Ok(false)
    }
    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn bytes_to_read(&self) -> serialport::Result<u32> {
        let mut d = self
            .device
            .lock()
            .map_err(|_| io::Error::other("模拟设备锁异常"))?;
        self.check(&d)?;
        // While sending files the worker only reads when the driver reports
        // available bytes. Poll timed sources here as well, without consuming.
        self.generate_source(&mut d, self.start.elapsed())?;
        Ok(d.pending.len() as u32)
    }
    fn bytes_to_write(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    fn clear(&self, which: ClearBuffer) -> serialport::Result<()> {
        if let Ok(mut d) = self.device.lock()
            && d.epoch == self.epoch
        {
            if !matches!(which, ClearBuffer::Output) {
                d.pending.clear();
            }
            if !matches!(which, ClearBuffer::Input) {
                d.clear_output();
            }
        }
        Ok(())
    }
    fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
        Err(serialport::Error::new(
            serialport::ErrorKind::InvalidInput,
            "模拟端口独占",
        ))
    }
    fn set_break(&self) -> serialport::Result<()> {
        Ok(())
    }
    fn clear_break(&self) -> serialport::Result<()> {
        Ok(())
    }
}
