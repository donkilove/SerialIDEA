use chrono::{DateTime, Local};
use serde::Serialize;
use serialport::{
    ClearBuffer, DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits,
};
use std::{
    io::{ErrorKind, Read, Write},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(5);
const WRITE_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_SEND: usize = 64 * 1024;
const COMMAND_CAPACITY: usize = 32;
const MAX_FRAME_BYTES: usize = 4096;
pub const DEFAULT_FRAME_MODE: char = 'I';
pub const DEFAULT_FRAME_TIMEOUT_MS: u64 = 20;
pub const MAX_FRAME_TIMEOUT_MS: u64 = 5000;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PortInfo {
    pub name: String,
    pub description: String,
}

pub fn list_ports() -> Vec<PortInfo> {
    let mut infos: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|port| {
            let description = match port.port_type {
                SerialPortType::UsbPort(usb) => usb
                    .product
                    .or(usb.manufacturer)
                    .unwrap_or_else(|| format!("USB {:04X}:{:04X}", usb.vid, usb.pid)),
                SerialPortType::BluetoothPort => "蓝牙串口".into(),
                SerialPortType::PciPort => "PCI 串口".into(),
                SerialPortType::Unknown => "系统串口".into(),
            };
            PortInfo {
                name: port.port_name,
                description,
            }
        })
        .collect();
    infos.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    infos.dedup_by(|a, b| a.name == b.name);
    infos
}

#[derive(Clone, Debug)]
pub struct Config {
    pub port: String,
    pub baud: u32,
    pub bits: u8,
    pub stop: u8,
    pub parity: char,
    pub flow: char,
    pub frame_mode: char,
    pub frame_timeout_ms: u64,
}

#[derive(Debug)]
pub enum Event {
    Opened,
    Data(bool, DateTime<Local>, Vec<u8>),
    Lines(LineStates),
    FileProgress {
        sent: u64,
        total: u64,
    },
    FileFinished {
        cancelled: bool,
        error: Option<String>,
    },
    CaptureState {
        active: bool,
        error: Option<String>,
    },
    /// Bytes omitted from the display queue, including TX and RX.
    Lost(usize),
    Error(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LineStates {
    pub cts: Option<bool>,
    pub dsr: Option<bool>,
    pub ri: Option<bool>,
    pub cd: Option<bool>,
}

enum Command {
    Send(Vec<u8>, Option<Arc<AtomicBool>>),
    SendFile(std::path::PathBuf),
    StartCapture(std::path::PathBuf),
    StopCapture,
    Dtr(bool),
    Rts(bool),
    SetFraming { mode: char, timeout_ms: u64 },
    SetBaudRate(u32, SyncSender<Result<(), String>>),
}

struct LinkControl {
    commands: SyncSender<Command>,
    file_cancelled: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    exited: Arc<(Mutex<bool>, Condvar)>,
    worker: Mutex<Option<thread::JoinHandle<()>>>,
    hardware_flow: bool,
}

// The worker holds only the stop flags. Dropping the last command handle must
// also stop a split link whose receiver has already been abandoned.
impl Drop for LinkControl {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct LinkHandle(Arc<LinkControl>);

impl LinkHandle {
    fn send_cmd(&self, cmd: Command, full_msg: &str) -> Result<(), String> {
        if self.0.closed.load(Ordering::Acquire) {
            return Err("连接已关闭".into());
        }
        self.0.commands.try_send(cmd).map_err(|err| match err {
            TrySendError::Full(_) => full_msg.into(),
            TrySendError::Disconnected(_) => "连接已关闭".into(),
        })
    }

    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        self.send_if_active(data, None)
    }

    pub(crate) fn send_if_active(
        &self,
        data: Vec<u8>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<(), String> {
        if data.is_empty() || data.len() > MAX_SEND {
            return Err(format!("单次发送长度应为 1 至 {MAX_SEND} 字节"));
        }
        self.send_cmd(Command::Send(data, cancel), "发送队列已满，请稍后重试")
    }

    pub fn send_file(&self, path: std::path::PathBuf) -> Result<(), String> {
        self.0.file_cancelled.store(false, Ordering::Release);
        self.send_cmd(Command::SendFile(path), "串口命令队列已满，请稍后重试")
    }

    pub fn cancel_file(&self) {
        self.0.file_cancelled.store(true, Ordering::Release);
    }

    pub fn start_capture(&self, path: std::path::PathBuf) -> Result<(), String> {
        self.send_cmd(Command::StartCapture(path), "串口命令队列已满，请稍后重试")
    }

    pub fn stop_capture(&self) -> Result<(), String> {
        self.send_cmd(Command::StopCapture, "串口命令队列已满，请稍后重试")
    }

    pub fn set_dtr(&self, enabled: bool) -> Result<(), String> {
        self.send_cmd(Command::Dtr(enabled), "串口命令队列已满，请稍后重试")
    }

    pub fn set_rts(&self, enabled: bool) -> Result<(), String> {
        if self.0.hardware_flow {
            return Err("RTS 由硬件流控自动管理，无法手动切换".into());
        }
        self.send_cmd(Command::Rts(enabled), "串口命令队列已满，请稍后重试")
    }

    pub fn set_framing(&self, mode: char, timeout_ms: u64) -> Result<(), String> {
        let valid_mode = match mode {
            'I' | 'N' | 'R' => mode,
            _ => return Err("不支持的分帧模式".into()),
        };
        let clamped = timeout_ms.min(MAX_FRAME_TIMEOUT_MS);
        self.send_cmd(
            Command::SetFraming {
                mode: valid_mode,
                timeout_ms: clamped,
            },
            "串口命令队列已满，请稍后重试",
        )
    }

    pub fn set_baud_rate(&self, baud: u32) -> Result<(), String> {
        if baud == 0 {
            return Err("波特率必须大于零".into());
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.send_cmd(
            Command::SetBaudRate(baud, tx),
            "串口命令队列已满，请稍后重试",
        )?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| "切换波特率超时或连接已关闭".to_string())?
    }

    pub fn close(&self) {
        self.0.closed.store(true, Ordering::Release);
        self.cancel_file();
    }

    pub fn close_and_wait(&self, timeout: Duration) {
        let _ = self.shutdown(timeout);
    }

    pub(crate) fn shutdown(&self, timeout: Duration) -> Result<(), String> {
        self.close();
        let (lock, cvar) = &*self.0.exited;
        let guard = lock.lock().map_err(|_| "串口退出锁异常")?;
        let (done, _) = cvar
            .wait_timeout_while(guard, timeout, |done| !*done)
            .map_err(|_| "等待串口退出失败")?;
        if !*done {
            return Err(format!("等待串口释放超时（{} 毫秒）", timeout.as_millis()));
        }
        drop(done);
        if let Some(worker) = self.0.worker.lock().map_err(|_| "串口线程锁异常")?.take() {
            worker.join().map_err(|_| "串口线程异常退出")?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn mock_for_test() -> (Self, Receiver<Vec<u8>>) {
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<Command>(32);
        let (sent_tx, sent_rx) = mpsc::channel::<Vec<u8>>();
        let handle = Self(Arc::new(LinkControl {
            commands: cmd_tx,
            file_cancelled: Arc::new(AtomicBool::new(false)),
            closed: Arc::new(AtomicBool::new(false)),
            exited: Arc::new((Mutex::new(true), Condvar::new())),
            worker: Mutex::new(None),
            hardware_flow: false,
        }));
        thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                if let Command::Send(bytes, _) = cmd {
                    let _ = sent_tx.send(bytes);
                }
            }
        });
        (handle, sent_rx)
    }
}

pub struct Link {
    pub events: Receiver<Event>,
    handle: LinkHandle,
}

impl Link {
    pub fn split(self) -> (LinkHandle, Receiver<Event>) {
        (self.handle, self.events)
    }

    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        self.handle.send(data)
    }
}

struct ExitSignal(Arc<(Mutex<bool>, Condvar)>);

impl Drop for ExitSignal {
    fn drop(&mut self) {
        let (lock, ready) = &*self.0;
        if let Ok(mut done) = lock.lock() {
            *done = true;
            ready.notify_all();
        }
    }
}

pub fn open(config: Config) -> Link {
    open_on(config, None)
}

// An I/O read may break into many short newline frames. Give the event pump
// about a second of scheduler headroom at 40-byte, 8N1 log records. The slot
// count stays bounded even for an invalid or arbitrarily high user baud rate.
fn event_capacity(baud: u32) -> usize {
    baud.div_ceil(40 * 10).clamp(512, 4096) as usize
}

pub(crate) fn open_on(config: Config, simulator: Option<crate::simulator::Simulator>) -> Link {
    let (tx, events) = mpsc::sync_channel(event_capacity(config.baud));
    let (commands, rx) = mpsc::sync_channel(COMMAND_CAPACITY);
    let file_cancelled = Arc::new(AtomicBool::new(false));
    let cancel = file_cancelled.clone();
    let closed = Arc::new(AtomicBool::new(false));
    let stop = closed.clone();
    let exited = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_exited = ExitSignal(exited.clone());
    let hardware_flow = config.flow == 'H';
    let mut output = Output {
        tx: tx.clone(),
        lost: 0,
        stop: stop.clone(),
    };
    let worker = thread::Builder::new()
        .name("serial-io".into())
        .spawn(move || {
            let _exited = worker_exited;
            let result = connect(&config, simulator.as_ref())
                .and_then(|port| run(port, config, &rx, &stop, &cancel, &mut output));
            drop(rx);
            if let Err(message) = result {
                if output.lost > 0 {
                    output.control(Event::Lost(output.lost));
                }
                output.control(Event::Error(message));
            }
        });
    let worker = match worker {
        Ok(worker) => Some(worker),
        Err(err) => {
            let _ = tx.send(Event::Error(format!("无法启动串口线程：{err}")));
            None
        }
    };
    Link {
        events,
        handle: LinkHandle(Arc::new(LinkControl {
            commands,
            file_cancelled,
            closed,
            exited,
            worker: Mutex::new(worker),
            hardware_flow,
        })),
    }
}

struct Output {
    tx: SyncSender<Event>,
    lost: usize,
    stop: Arc<AtomicBool>,
}

impl Output {
    // Critical notifications may wait for space, but shutdown must still
    // release the OS handle even if nobody is draining a full event queue.
    fn control(&self, mut event: Event) -> bool {
        loop {
            match self.tx.try_send(event) {
                Ok(()) => return true,
                Err(TrySendError::Full(pending)) if !self.stop.load(Ordering::Acquire) => {
                    event = pending;
                    thread::sleep(POLL);
                }
                Err(_) => return false,
            }
        }
    }

    fn report_loss(&mut self) {
        if self.lost > 0 && self.tx.try_send(Event::Lost(self.lost)).is_ok() {
            self.lost = 0;
        }
    }

    fn data_at(&mut self, sent: bool, time: DateTime<Local>, bytes: Vec<u8>) {
        self.report_loss();
        let size = bytes.len();
        if self.lost > 0 {
            self.lost = self.lost.saturating_add(size);
        } else if let Err(err) = self.tx.try_send(Event::Data(sent, time, bytes)) {
            let dropped = match err {
                TrySendError::Full(Event::Data(_, _, bytes)) => bytes.len(),
                TrySendError::Full(_) | TrySendError::Disconnected(_) => size,
            };
            self.lost = self.lost.saturating_add(dropped);
        }
    }

    fn data(&mut self, sent: bool, bytes: Vec<u8>) {
        self.data_at(sent, Local::now(), bytes);
    }
}

/// Assembles fragmented serial `read()` chunks into logical frames via idle timeout, newline, or raw mode.
struct RxAssembler {
    buf: Vec<u8>,
    first_at: Option<DateTime<Local>>,
    last_at: Option<Instant>,
    mode: char,
    timeout: Duration,
}

impl RxAssembler {
    fn new(mode: char, timeout_ms: u64) -> Self {
        let normalized_mode = match mode {
            'I' | 'N' | 'R' => mode,
            _ => DEFAULT_FRAME_MODE,
        };
        Self {
            buf: Vec::with_capacity(256),
            first_at: None,
            last_at: None,
            mode: normalized_mode,
            timeout: Duration::from_millis(timeout_ms.min(MAX_FRAME_TIMEOUT_MS)),
        }
    }

    fn set_framing(&mut self, mode: char, timeout_ms: u64, out: &mut Output) {
        let normalized_mode = match mode {
            'I' | 'N' | 'R' => mode,
            _ => DEFAULT_FRAME_MODE,
        };
        let next_timeout = Duration::from_millis(timeout_ms.min(MAX_FRAME_TIMEOUT_MS));
        let mode_changed = normalized_mode != self.mode;
        self.mode = normalized_mode;
        self.timeout = next_timeout;
        if mode_changed || self.mode == 'R' || (self.mode == 'I' && self.timeout.is_zero()) {
            self.flush(out);
        }
    }

    fn push(&mut self, chunk: &[u8], now: Instant, wall: DateTime<Local>, out: &mut Output) {
        if chunk.is_empty() {
            return;
        }
        match self.mode {
            'R' => {
                out.data_at(false, wall, chunk.to_vec());
            }
            'N' => {
                let mut start = 0usize;
                while start < chunk.len() {
                    if let Some(rel_nl) = chunk[start..].iter().position(|&b| b == b'\n') {
                        let end = start + rel_nl + 1;
                        if self.buf.is_empty() {
                            self.first_at = Some(wall);
                        }
                        self.buf.extend_from_slice(&chunk[start..end]);
                        self.flush(out);
                        start = end;
                    } else {
                        if self.buf.is_empty() {
                            self.first_at = Some(wall);
                        }
                        self.buf.extend_from_slice(&chunk[start..]);
                        self.last_at = Some(now);
                        if self.buf.len() >= MAX_FRAME_BYTES {
                            self.flush(out);
                        }
                        break;
                    }
                }
            }
            _ => {
                if self.timeout.is_zero() {
                    out.data_at(false, wall, chunk.to_vec());
                    return;
                }
                if self.buf.is_empty() {
                    self.first_at = Some(wall);
                }
                self.buf.extend_from_slice(chunk);
                self.last_at = Some(now);
                if self.buf.len() >= MAX_FRAME_BYTES {
                    self.flush(out);
                }
            }
        }
    }

    fn flush_if_idle(&mut self, now: Instant, out: &mut Output) {
        if self.mode != 'I' {
            return;
        }
        if let Some(last) = self.last_at
            && !self.buf.is_empty()
            && now.saturating_duration_since(last) >= self.timeout
        {
            self.flush(out);
        }
    }

    fn flush(&mut self, out: &mut Output) {
        if self.buf.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.buf);
        let time = self.first_at.take().unwrap_or_else(Local::now);
        self.last_at = None;
        out.data_at(false, time, bytes);
    }
}

fn write_chunk(
    port: &mut Box<dyn SerialPort>,
    data: &[u8],
    stop: &AtomicBool,
    cancelled: Option<&AtomicBool>,
    is_hardware_flow: bool,
    sent_prefix: u64,
    label: &str,
) -> Result<bool, String> {
    port.set_timeout(WRITE_TIMEOUT)
        .map_err(|err| format!("无法设置{label}超时：{err}"))?;
    let mut written = 0usize;
    let res = loop {
        if stop.load(Ordering::Acquire)
            || cancelled.is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            break Ok(true);
        }
        if written >= data.len() {
            break Ok(false);
        }
        match port.write(&data[written..]) {
            Ok(0) => {
                break Err(format_write_timeout(
                    port,
                    is_hardware_flow,
                    sent_prefix + written as u64,
                    label,
                ));
            }
            Ok(n) => written += n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == ErrorKind::TimedOut => {
                break Err(format_write_timeout(
                    port,
                    is_hardware_flow,
                    sent_prefix + written as u64,
                    label,
                ));
            }
            Err(err) => {
                break Err(format!(
                    "{label}失败，已写入 {} 字节：{err}",
                    sent_prefix + written as u64
                ));
            }
        }
    };
    let restore = port.set_timeout(POLL);
    let cancelled = res?;
    restore.map_err(|err| format!("无法恢复串口读取超时：{err}"))?;
    Ok(cancelled)
}

fn format_write_timeout(
    port: &mut Box<dyn SerialPort>,
    is_hardware_flow: bool,
    written: u64,
    label: &str,
) -> String {
    if is_hardware_flow && port.read_clear_to_send().ok() == Some(false) {
        format!(
            "{label}超时，已写入 {written} 字节（已启用 RTS/CTS 硬件流控但 CTS 为低电平，若未接流控线请将流控设为「无」）"
        )
    } else {
        format!("{label}超时，已写入 {written} 字节")
    }
}

struct ActiveFileTransfer {
    file: std::fs::File,
    total: u64,
    sent: u64,
    chunk_size: usize,
    last_progress: Instant,
}

enum FileStep {
    Continue,
    Done {
        cancelled: bool,
        error: Option<String>,
    },
}

fn file_chunk_size_for_baud(baud: u32) -> usize {
    // Keep each chunk write well within WRITE_TIMEOUT (1500ms) even at low baud rates,
    // while preserving 4096-byte chunks at 115200+ baud and letting RX reads interleave.
    ((baud as usize) / 25).clamp(256, 4096)
}

fn open_file_transfer(path: std::path::PathBuf, baud: u32) -> Result<ActiveFileTransfer, String> {
    let file = std::fs::File::open(&path)
        .map_err(|error| format!("无法读取文件 {}：{error}", path.display()))?;
    let total = file
        .metadata()
        .map_err(|error| format!("无法读取文件信息：{error}"))?
        .len();
    Ok(ActiveFileTransfer {
        file,
        total,
        sent: 0,
        chunk_size: file_chunk_size_for_baud(baud),
        last_progress: Instant::now(),
    })
}

fn step_file_transfer(
    transfer: &mut ActiveFileTransfer,
    port: &mut Box<dyn SerialPort>,
    stop: &AtomicBool,
    cancelled: &AtomicBool,
    is_hardware_flow: bool,
    out: &mut Output,
) -> FileStep {
    if stop.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire) {
        return FileStep::Done {
            cancelled: true,
            error: None,
        };
    }
    let mut buf = [0u8; 4096];
    let limit = transfer.chunk_size.min(buf.len());
    let count = match transfer.file.read(&mut buf[..limit]) {
        Ok(n) => n,
        Err(error) => {
            return FileStep::Done {
                cancelled: false,
                error: Some(format!("读取文件失败：{error}")),
            };
        }
    };
    if count == 0 {
        let _ = out.tx.try_send(Event::FileProgress {
            sent: transfer.sent,
            total: transfer.total,
        });
        return FileStep::Done {
            cancelled: false,
            error: None,
        };
    }
    let chunk = &buf[..count];
    match write_chunk(
        port,
        chunk,
        stop,
        Some(cancelled),
        is_hardware_flow,
        transfer.sent,
        "文件发送",
    ) {
        Ok(true) => FileStep::Done {
            cancelled: true,
            error: None,
        },
        Ok(false) => {
            out.data(true, chunk.to_vec());
            transfer.sent += count as u64;
            if transfer.last_progress.elapsed() >= Duration::from_millis(100)
                || transfer.sent >= transfer.total
            {
                let _ = out.tx.try_send(Event::FileProgress {
                    sent: transfer.sent,
                    total: transfer.total,
                });
                transfer.last_progress = Instant::now();
            }
            if transfer.sent >= transfer.total {
                FileStep::Done {
                    cancelled: false,
                    error: None,
                }
            } else {
                FileStep::Continue
            }
        }
        Err(error) => FileStep::Done {
            cancelled: false,
            error: Some(error),
        },
    }
}

fn start_capture(path: std::path::PathBuf, capture: &mut Option<std::fs::File>, out: &mut Output) {
    if capture.is_some() {
        out.control(Event::CaptureState {
            active: true,
            error: Some("正在写盘，请先停止当前记录".into()),
        });
        return;
    }
    match std::fs::File::create(&path) {
        Ok(file) => {
            *capture = Some(file);
            out.control(Event::CaptureState {
                active: true,
                error: None,
            });
        }
        Err(error) => {
            out.control(Event::CaptureState {
                active: false,
                error: Some(format!("无法创建接收记录文件：{error}")),
            });
        }
    }
}

fn stop_capture(capture: &mut Option<std::fs::File>, out: &mut Output) {
    let result = capture.take().map_or(Ok(()), |mut file| file.flush());
    out.control(Event::CaptureState {
        active: false,
        error: result
            .err()
            .map(|error| format!("写入接收记录失败：{error}")),
    });
}

fn record_received(capture: &mut Option<std::fs::File>, bytes: &[u8], out: &mut Output) {
    let Some(file) = capture.as_mut() else {
        return;
    };
    if let Err(error) = file.write_all(bytes) {
        *capture = None;
        out.control(Event::CaptureState {
            active: false,
            error: Some(format!("写入接收记录失败：{error}")),
        });
    }
}

fn open_error(name: &str, err: serialport::Error) -> String {
    // Windows maps both ERROR_ACCESS_DENIED and ERROR_FILE_NOT_FOUND to NoDevice.
    let hint = match err.kind() {
        serialport::ErrorKind::NoDevice
        | serialport::ErrorKind::Io(ErrorKind::PermissionDenied) => {
            "，请检查设备是否在线、被其他程序占用或缺少权限"
        }
        serialport::ErrorKind::InvalidInput => "，请检查波特率和串口参数",
        _ => "",
    };
    format!("无法打开 {name}{hint}：{err}")
}

fn connect(
    config: &Config,
    simulator: Option<&crate::simulator::Simulator>,
) -> Result<Box<dyn SerialPort>, String> {
    if config.port.trim().is_empty() {
        return Err("请先选择串口设备".into());
    }
    let bits = match config.bits {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        8 => DataBits::Eight,
        _ => return Err("数据位应为 5 至 8".into()),
    };
    let stop = match config.stop {
        1 => StopBits::One,
        2 => StopBits::Two,
        _ => return Err("停止位应为 1 或 2".into()),
    };
    let parity = match config.parity {
        'N' => Parity::None,
        'O' => Parity::Odd,
        'E' => Parity::Even,
        _ => return Err("不支持的校验模式".into()),
    };
    let flow = match config.flow {
        'N' => FlowControl::None,
        'H' => FlowControl::Hardware,
        'S' => FlowControl::Software,
        _ => return Err("不支持的流控模式".into()),
    };
    if config.baud == 0 {
        return Err("波特率必须大于零".into());
    }
    if let Some(simulator) = simulator
        && simulator.routes(&config.port)
    {
        return simulator.open(config, bits, stop, parity, flow, POLL);
    }
    let port = serialport::new(&config.port, config.baud)
        .data_bits(bits)
        .stop_bits(stop)
        .parity(parity)
        .flow_control(flow)
        .timeout(POLL)
        .open()
        .map_err(|err| open_error(&config.port, err))?;
    // Purge stale driver TX/RX queues and clear any lingering comm error flags (e.g. after RTS/CTS timeout).
    let _ = port.clear(ClearBuffer::All);
    let _ = port.bytes_to_read();
    Ok(port)
}

fn run(
    mut port: Box<dyn SerialPort>,
    mut config: Config,
    rx: &Receiver<Command>,
    stop: &AtomicBool,
    file_cancelled: &AtomicBool,
    out: &mut Output,
) -> Result<(), String> {
    let is_hardware_flow = config.flow == 'H';
    if !out.control(Event::Opened) {
        let _ = port.clear(ClearBuffer::All);
        return Ok(());
    }
    let mut capture = None;
    let mut active_file: Option<ActiveFileTransfer> = None;
    let mut buf = [0; 4096];
    let mut assembler = RxAssembler::new(config.frame_mode, config.frame_timeout_ms);
    let mut last_lines = None;
    let mut next_line_poll = Instant::now();
    while !stop.load(Ordering::Acquire) {
        out.report_loss();
        // Even a continuously refilled queue must yield to RX and line polls.
        for command in rx.try_iter().take(COMMAND_CAPACITY) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            match command {
                Command::Send(data, cancelled) => {
                    // Cancel work already queued by a timer or a running sequence.
                    if cancelled
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::Acquire))
                    {
                        continue;
                    }
                    // Flush any buffered RX bytes before transmitting so causal order is preserved.
                    assembler.flush(out);
                    match write_chunk(
                        &mut port,
                        &data,
                        stop,
                        None,
                        is_hardware_flow,
                        0,
                        "串口写入",
                    ) {
                        Ok(false) => out.data(true, data),
                        Ok(true) => {}
                        Err(err) => {
                            let _ = port.clear(ClearBuffer::All);
                            return Err(err);
                        }
                    }
                }
                Command::SendFile(path) => {
                    assembler.flush(out);
                    match open_file_transfer(path, config.baud) {
                        Ok(transfer) => {
                            if transfer.total == 0 {
                                let _ = out.tx.try_send(Event::FileProgress { sent: 0, total: 0 });
                                out.control(Event::FileFinished {
                                    cancelled: false,
                                    error: None,
                                });
                            } else {
                                active_file = Some(transfer);
                            }
                        }
                        Err(error) => {
                            out.control(Event::FileFinished {
                                cancelled: false,
                                error: Some(error),
                            });
                        }
                    }
                }
                Command::StartCapture(path) => start_capture(path, &mut capture, out),
                Command::StopCapture => stop_capture(&mut capture, out),
                Command::Dtr(enabled) => {
                    port.write_data_terminal_ready(enabled)
                        .map_err(|err| format!("设置 DTR 失败：{err}"))?;
                    next_line_poll = Instant::now();
                }
                Command::Rts(enabled) => {
                    port.write_request_to_send(enabled)
                        .map_err(|err| format!("设置 RTS 失败：{err}"))?;
                    next_line_poll = Instant::now();
                }
                Command::SetFraming { mode, timeout_ms } => {
                    assembler.set_framing(mode, timeout_ms, out)
                }
                Command::SetBaudRate(baud, reply) => {
                    let result = port
                        .set_baud_rate(baud)
                        .map_err(|err| format!("切换波特率失败：{err}"));
                    if result.is_ok() {
                        config.baud = baud;
                        if let Some(transfer) = active_file.as_mut() {
                            transfer.chunk_size = file_chunk_size_for_baud(baud);
                        }
                    }
                    let _ = reply.send(result);
                }
            }
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        if let Some(transfer) = active_file.as_mut() {
            match step_file_transfer(
                transfer,
                &mut port,
                stop,
                file_cancelled,
                is_hardware_flow,
                out,
            ) {
                FileStep::Continue => {}
                FileStep::Done { cancelled, error } => {
                    active_file = None;
                    out.control(Event::FileFinished { cancelled, error });
                }
            }
        }
        let now = Instant::now();
        if now >= next_line_poll {
            let lines = LineStates {
                cts: port.read_clear_to_send().ok(),
                dsr: port.read_data_set_ready().ok(),
                ri: port.read_ring_indicator().ok(),
                cd: port.read_carrier_detect().ok(),
            };
            if Some(lines) != last_lines && out.tx.try_send(Event::Lines(lines)).is_ok() {
                last_lines = Some(lines);
            }
            next_line_poll = now + Duration::from_millis(250);
        }
        // During active file transfer, only call port.read() when bytes are already queued in
        // the driver RX buffer so we interleave RX/capture without adding a 5ms poll stall per chunk.
        let should_read = active_file.is_none() || port.bytes_to_read().unwrap_or(0) > 0;
        if should_read {
            match port.read(&mut buf) {
                Ok(0) => {
                    assembler.flush(out);
                    return Err("串口已断开".into());
                }
                Ok(n) => {
                    record_received(&mut capture, &buf[..n], out);
                    assembler.push(&buf[..n], Instant::now(), Local::now(), out);
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
                    ) =>
                {
                    assembler.flush_if_idle(Instant::now(), out);
                }
                Err(err) => {
                    assembler.flush(out);
                    let _ = port.clear(ClearBuffer::All);
                    return Err(format!("串口读取失败：{err}"));
                }
            }
        } else {
            assembler.flush_if_idle(Instant::now(), out);
        }
    }
    assembler.flush(out);
    let _ = port.clear(ClearBuffer::All);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(link: &Link) -> Event {
        link.events.recv_timeout(Duration::from_secs(2)).unwrap()
    }

    #[test]
    fn open_error_retains_driver_message_and_does_not_guess_a_single_cause() {
        let msg = open_error(
            "TEST",
            serialport::Error::new(serialport::ErrorKind::NoDevice, "Access is denied"),
        );
        for s in ["TEST", "设备是否在线", "占用", "权限", "Access is denied"] {
            assert!(msg.contains(s), "{msg}");
        }
    }

    #[test]
    fn closing_a_split_link_releases_a_full_event_queue_and_rejects_commands() {
        let (tx, _undrained) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let out = Output {
            tx,
            lost: 0,
            stop: stop.clone(),
        };
        assert!(out.control(Event::Opened));
        let worker = thread::spawn(move || out.control(Event::Error("已断开".into())));
        stop.store(true, Ordering::Release);
        assert!(!worker.join().unwrap());

        let (handle, _sent) = LinkHandle::mock_for_test();
        handle.close();
        assert!(handle.send(vec![1]).is_err());
        assert!(handle.set_dtr(true).is_err());
    }

    #[test]
    fn empty_port_is_rejected() {
        let link = open(Config {
            port: String::new(),
            baud: 115200,
            bits: 8,
            stop: 1,
            parity: 'N',
            flow: 'N',
            frame_mode: DEFAULT_FRAME_MODE,
            frame_timeout_ms: DEFAULT_FRAME_TIMEOUT_MS,
        });
        assert!(matches!(next(&link), Event::Error(msg) if msg.contains("串口设备")));
    }

    #[test]
    fn invalid_config_is_terminal() {
        let link = open(Config {
            port: "COM999".into(),
            baud: 115200,
            bits: 8,
            stop: 1,
            parity: 'X',
            flow: 'N',
            frame_mode: DEFAULT_FRAME_MODE,
            frame_timeout_ms: DEFAULT_FRAME_TIMEOUT_MS,
        });
        assert!(matches!(next(&link), Event::Error(msg) if msg.contains("校验")));
        assert!(link.send(vec![1]).is_err());
        assert!(matches!(
            link.events.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn high_rate_newlines_survive_a_stalled_consumer_and_still_count_overflow() {
        assert_eq!(event_capacity(115_200), 512);
        assert_eq!(event_capacity(u32::MAX), 4096);
        let capacity = event_capacity(921_600);
        let (tx, rx) = mpsc::sync_channel(capacity);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        let mut asm = RxAssembler::new('N', 20);
        let mut frame = vec![b'#'; 40];
        frame[39] = b'\n';
        // Deliberately withhold reads for an entire second's worth of input.
        for _ in 0..2304 {
            asm.push(&frame, Instant::now(), Local::now(), &mut out);
        }
        assert_eq!(out.lost, 0);
        asm.push(&frame, Instant::now(), Local::now(), &mut out);
        assert_eq!(out.lost, 40);
        for _ in 0..2304 {
            assert!(matches!(rx.try_recv(),Ok(Event::Data(false,_,bytes)) if bytes==frame));
        }
        out.report_loss();
        assert!(matches!(rx.try_recv(), Ok(Event::Lost(40))));
    }

    #[test]
    fn overflow_counts_bytes_once() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        out.data(true, vec![1]);
        out.data(false, vec![2, 3]);
        out.data(true, vec![4]);
        assert!(matches!(rx.try_recv(), Ok(Event::Data(true, _, bytes)) if bytes == [1]));
        out.report_loss();
        assert!(matches!(rx.try_recv(), Ok(Event::Lost(3))));
        out.data(false, vec![5]);
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, bytes)) if bytes == [5]));
    }

    #[test]
    fn rx_assembler_coalesces_within_idle_timeout() {
        let (tx, rx) = mpsc::sync_channel(8);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        let mut asm = RxAssembler::new('I', 20);
        let t0 = Instant::now();
        let w0 = Local::now();

        asm.push(b"0", t0, w0, &mut out);
        asm.push(b"0", t0 + Duration::from_millis(5), Local::now(), &mut out);
        asm.push(
            b"0001",
            t0 + Duration::from_millis(12),
            Local::now(),
            &mut out,
        );

        // Still within 20ms idle window after last chunk
        asm.flush_if_idle(t0 + Duration::from_millis(25), &mut out);
        assert!(rx.try_recv().is_err());

        // Past 20ms idle window -> emits one complete frame with first-byte timestamp
        asm.flush_if_idle(t0 + Duration::from_millis(33), &mut out);
        assert!(matches!(
            rx.try_recv(),
            Ok(Event::Data(false, ts, bytes)) if ts == w0 && bytes == b"000001"
        ));
    }

    #[test]
    fn rx_assembler_newline_splits_and_joins_across_chunks() {
        let (tx, rx) = mpsc::sync_channel(8);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        let mut asm = RxAssembler::new('N', 20);
        let t0 = Instant::now();

        // Two full lines + one partial line in one chunk
        asm.push(b"OK\r\nREADY\nPART", t0, Local::now(), &mut out);
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, b)) if b == b"OK\r\n"));
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, b)) if b == b"READY\n"));
        assert!(rx.try_recv().is_err());

        // Idle timeout should NOT split an incomplete line in newline mode
        asm.flush_if_idle(t0 + Duration::from_secs(1), &mut out);
        assert!(rx.try_recv().is_err());

        // Completing chunk finishes the partial line
        asm.push(
            b"-2\r\n",
            t0 + Duration::from_secs(1),
            Local::now(),
            &mut out,
        );
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, b)) if b == b"PART-2\r\n"));
    }

    #[test]
    fn rx_assembler_raw_mode_emits_immediately() {
        let (tx, rx) = mpsc::sync_channel(8);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        let mut asm = RxAssembler::new('R', 50);
        asm.push(b"0", Instant::now(), Local::now(), &mut out);
        asm.push(b"1", Instant::now(), Local::now(), &mut out);
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, bytes)) if bytes == b"0"));
        assert!(matches!(rx.try_recv(), Ok(Event::Data(false, _, bytes)) if bytes == b"1"));
    }

    #[test]
    fn rx_assembler_flushes_at_max_frame_size() {
        let (tx, rx) = mpsc::sync_channel(8);
        let mut out = Output {
            tx,
            lost: 0,
            stop: Arc::default(),
        };
        let mut asm = RxAssembler::new('I', 50);
        let chunk = vec![0xAA; MAX_FRAME_BYTES];
        asm.push(&chunk, Instant::now(), Local::now(), &mut out);
        assert!(
            matches!(rx.try_recv(), Ok(Event::Data(false, _, bytes)) if bytes.len() == MAX_FRAME_BYTES)
        );
    }

    #[test]
    fn bounded_send_and_drop() {
        let (commands, rx) = mpsc::sync_channel(1);
        let closed = Arc::new(AtomicBool::new(false));
        let link = Link {
            events: mpsc::channel().1,
            handle: LinkHandle(Arc::new(LinkControl {
                commands,
                file_cancelled: Arc::new(AtomicBool::new(false)),
                closed: closed.clone(),
                exited: Arc::new((Mutex::new(true), Condvar::new())),
                worker: Mutex::new(None),
                hardware_flow: false,
            })),
        };
        assert!(link.send(vec![]).is_err());
        assert!(link.send(vec![0; MAX_SEND + 1]).is_err());
        link.send(vec![1; MAX_SEND]).unwrap();
        assert!(link.send(vec![2]).unwrap_err().contains("已满"));
        drop(link);
        assert!(closed.load(Ordering::Acquire));
        assert!(
            matches!(rx.try_recv(), Ok(Command::Send(data, None)) if data == vec![1; MAX_SEND])
        );
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn file_chunk_size_scales_with_baud_and_close_and_wait_wakes() {
        assert_eq!(file_chunk_size_for_baud(1200), 256);
        assert_eq!(file_chunk_size_for_baud(9600), 384);
        assert_eq!(file_chunk_size_for_baud(115200), 4096);
        assert_eq!(file_chunk_size_for_baud(921600), 4096);

        let link = open(Config {
            port: String::new(),
            baud: 115200,
            bits: 8,
            stop: 1,
            parity: 'N',
            flow: 'N',
            frame_mode: DEFAULT_FRAME_MODE,
            frame_timeout_ms: DEFAULT_FRAME_TIMEOUT_MS,
        });
        let (handle, _events) = link.split();
        let started = Instant::now();
        handle.close_and_wait(Duration::from_secs(2));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    #[ignore]
    fn hardware_loopback_round_trip() {
        let port = std::env::var("SERIALIDEA_HW_PORT")
            .or_else(|_| std::env::var("COMTESTER_HW_PORT"))
            .expect("set SERIALIDEA_HW_PORT (e.g. COM10) to run hardware loopback test");
        let baud = std::env::var("SERIALIDEA_HW_BAUD")
            .or_else(|_| std::env::var("COMTESTER_HW_BAUD"))
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(9600);

        // Verify 5x HEX + 5x UTF-8 single-frame echoes with default 20ms frame coalescing.
        let link = open(Config {
            port,
            baud,
            bits: 8,
            stop: 1,
            parity: 'N',
            flow: 'N',
            frame_mode: DEFAULT_FRAME_MODE,
            frame_timeout_ms: DEFAULT_FRAME_TIMEOUT_MS,
        });
        assert!(matches!(next(&link), Event::Opened));

        let cases: &[&[u8]] = &[
            &[0x00, 0x00, 0x01],
            &[0x00, 0x00, 0x01],
            &[0x00, 0x00, 0x01],
            &[0x00, 0x00, 0x01],
            &[0x00, 0x00, 0x01],
            b"000001",
            b"000001",
            b"000001",
            b"000001",
            b"000001",
        ];

        for (idx, payload) in cases.iter().enumerate() {
            link.send(payload.to_vec()).unwrap();
            let mut received = None;
            let deadline = Instant::now() + Duration::from_secs(2);
            while received.is_none() && Instant::now() < deadline {
                match link.events.recv_timeout(Duration::from_millis(200)) {
                    Ok(Event::Data(false, _, bytes)) => received = Some(bytes),
                    Ok(Event::Error(err)) => panic!("unexpected error on frame #{idx}: {err}"),
                    _ => {}
                }
            }
            assert_eq!(
                received.as_deref(),
                Some(*payload),
                "frame #{idx} mismatch or split"
            );
        }
    }
}
