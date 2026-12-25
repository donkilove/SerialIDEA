use chrono::{DateTime, Local};
use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};
use std::{
    io::{ErrorKind, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::Duration,
};

const POLL: Duration = Duration::from_millis(10);
const MAX_SEND: usize = 64 * 1024;

pub fn ports() -> Vec<String> {
    let mut names: Vec<_> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|port| port.port_name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub struct Config {
    pub port: Option<String>,
    pub baud: u32,
    pub bits: u8,
    pub stop: u8,
    pub parity: char,
    pub flow: char,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineStates {
    pub cts: Option<bool>,
    pub dsr: Option<bool>,
    pub ri: Option<bool>,
    pub cd: Option<bool>,
}

enum Command {
    Send(Vec<u8>),
    SendFile(std::path::PathBuf),
    StartCapture(std::path::PathBuf),
    StopCapture,
    Dtr(bool),
    Rts(bool),
}

pub struct Link {
    pub events: Receiver<Event>,
    commands: SyncSender<Command>,
    file_cancelled: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Link {
    /// A successful enqueue is not a write confirmation. Wait for TX data.
    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        if data.is_empty() || data.len() > MAX_SEND {
            return Err(format!("单次发送长度应为 1 至 {MAX_SEND} 字节"));
        }
        self.commands
            .try_send(Command::Send(data))
            .map_err(|err| match err {
                TrySendError::Full(_) => "发送队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }

    pub fn send_file(&self, path: std::path::PathBuf) -> Result<(), String> {
        self.file_cancelled.store(false, Ordering::Release);
        self.commands
            .try_send(Command::SendFile(path))
            .map_err(|err| match err {
                TrySendError::Full(_) => "串口命令队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }

    pub fn cancel_file(&self) {
        self.file_cancelled.store(true, Ordering::Release);
    }

    pub fn start_capture(&self, path: std::path::PathBuf) -> Result<(), String> {
        self.commands
            .try_send(Command::StartCapture(path))
            .map_err(|err| match err {
                TrySendError::Full(_) => "串口命令队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }

    pub fn stop_capture(&self) -> Result<(), String> {
        self.commands
            .try_send(Command::StopCapture)
            .map_err(|err| match err {
                TrySendError::Full(_) => "串口命令队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }

    pub fn set_dtr(&self, enabled: bool) -> Result<(), String> {
        self.commands
            .try_send(Command::Dtr(enabled))
            .map_err(|err| match err {
                TrySendError::Full(_) => "串口命令队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }

    pub fn set_rts(&self, enabled: bool) -> Result<(), String> {
        self.commands
            .try_send(Command::Rts(enabled))
            .map_err(|err| match err {
                TrySendError::Full(_) => "串口命令队列已满，请稍后重试".into(),
                TrySendError::Disconnected(_) => "连接已关闭".into(),
            })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Don't drain queued commands into the device after disconnect.
        self.closed.store(true, Ordering::Release);
    }
}

pub fn open(config: Config) -> Link {
    let (tx, events) = mpsc::sync_channel(256);
    let (commands, rx) = mpsc::sync_channel(32);
    let file_cancelled = Arc::new(AtomicBool::new(false));
    let cancel = file_cancelled.clone();
    let closed = Arc::new(AtomicBool::new(false));
    let stop = closed.clone();
    let mut output = Output {
        tx: tx.clone(),
        lost: 0,
    };
    let worker = thread::Builder::new()
        .name("serial-io".into())
        .spawn(move || {
            let result = run(config, &rx, &stop, &cancel, &mut output);
            drop(rx);
            // The port has been released. Terminal notifications can wait for space.
            if let Err(message) = result {
                if output.lost > 0 {
                    let _ = output.tx.send(Event::Lost(output.lost));
                }
                let _ = output.tx.send(Event::Error(message));
            }
        });
    if let Err(err) = worker {
        let _ = tx.send(Event::Error(format!("无法启动串口线程：{err}")));
    }
    Link {
        events,
        commands,
        file_cancelled,
        closed,
    }
}

struct Output {
    tx: SyncSender<Event>,
    lost: usize,
}

impl Output {
    fn report_loss(&mut self) {
        if self.lost > 0 && self.tx.try_send(Event::Lost(self.lost)).is_ok() {
            self.lost = 0;
        }
    }

    fn data(&mut self, sent: bool, bytes: Vec<u8>) {
        self.report_loss();
        let size = bytes.len();
        if self.lost > 0 {
            self.lost = self.lost.saturating_add(size);
        } else if let Err(err) = self.tx.try_send(Event::Data(sent, Local::now(), bytes)) {
            let dropped = match err {
                TrySendError::Full(Event::Data(_, _, bytes)) => bytes.len(),
                TrySendError::Full(_) | TrySendError::Disconnected(_) => size,
            };
            self.lost = self.lost.saturating_add(dropped);
        }
    }
}

fn send_file(
    path: std::path::PathBuf,
    mut port: Option<&mut Box<dyn SerialPort>>,
    stop: &AtomicBool,
    cancelled: &AtomicBool,
    capture: &mut Option<std::fs::File>,
    out: &mut Output,
) -> Result<bool, String> {
    let mut file = std::fs::File::open(&path)
        .map_err(|error| format!("无法读取文件 {}：{error}", path.display()))?;
    let total = file
        .metadata()
        .map_err(|error| format!("无法读取文件信息：{error}"))?
        .len();
    let mut sent = 0u64;
    let mut last_progress = std::time::Instant::now();
    let mut buf = [0; 4096];
    loop {
        if stop.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire) {
            return Ok(true);
        }
        let count = file
            .read(&mut buf)
            .map_err(|error| format!("读取文件失败：{error}"))?;
        if count == 0 {
            break;
        }
        let chunk = &buf[..count];
        if let Some(port) = port.as_deref_mut() {
            let mut written = 0;
            while written < chunk.len() {
                if stop.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire) {
                    return Ok(true);
                }
                match port.write(&chunk[written..]) {
                    Ok(0) => return Err(format!("文件发送超时，已写入 {sent} 字节")),
                    Ok(n) => written += n,
                    Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                    Err(error) => {
                        return Err(format!("文件发送失败，已写入 {sent} 字节：{error}"));
                    }
                }
            }
        }
        out.data(true, chunk.to_vec());
        if port.is_none() {
            record_received(capture, chunk, out);
            out.data(false, chunk.to_vec());
        }
        sent += count as u64;
        if last_progress.elapsed() >= Duration::from_millis(100) {
            let _ = out.tx.try_send(Event::FileProgress { sent, total });
            last_progress = std::time::Instant::now();
        }
    }
    let _ = out.tx.try_send(Event::FileProgress { sent, total });
    Ok(false)
}

fn start_capture(path: std::path::PathBuf, capture: &mut Option<std::fs::File>, out: &mut Output) {
    match std::fs::File::create(&path) {
        Ok(file) => {
            *capture = Some(file);
            let _ = out.tx.send(Event::CaptureState {
                active: true,
                error: None,
            });
        }
        Err(error) => {
            let _ = out.tx.send(Event::CaptureState {
                active: false,
                error: Some(format!("无法创建接收记录文件：{error}")),
            });
        }
    }
}

fn stop_capture(capture: &mut Option<std::fs::File>, out: &mut Output) {
    let result = capture.take().map_or(Ok(()), |mut file| file.flush());
    let _ = out.tx.send(Event::CaptureState {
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
        let _ = out.tx.send(Event::CaptureState {
            active: false,
            error: Some(format!("写入接收记录失败：{error}")),
        });
    }
}

fn connect(config: Config) -> Result<Option<Box<dyn SerialPort>>, String> {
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
    let Some(name) = config.port else {
        return Ok(None);
    };
    serialport::new(&name, config.baud)
        .data_bits(bits)
        .stop_bits(stop)
        .parity(parity)
        .flow_control(flow)
        .timeout(POLL)
        .open()
        .map(Some)
        .map_err(|err| format!("无法打开 {name}：{err}"))
}

fn run(
    config: Config,
    rx: &Receiver<Command>,
    stop: &AtomicBool,
    file_cancelled: &AtomicBool,
    out: &mut Output,
) -> Result<(), String> {
    let connection = connect(config)?;
    if out.tx.send(Event::Opened).is_err() {
        return Ok(());
    }
    let mut capture = None;
    let Some(mut port) = connection else {
        while !stop.load(Ordering::Acquire) {
            out.report_loss();
            match rx.recv_timeout(POLL) {
                Ok(Command::Send(data)) => {
                    out.data(true, data.clone());
                    record_received(&mut capture, &data, out);
                    // The loopback is a byte-for-byte transport, so report one
                    // receive packet for each successful send command.
                    out.data(false, data);
                }
                Ok(Command::SendFile(path)) => {
                    let result = send_file(path, None, stop, file_cancelled, &mut capture, out);
                    let event = match result {
                        Ok(cancelled) => Event::FileFinished {
                            cancelled,
                            error: None,
                        },
                        Err(error) => Event::FileFinished {
                            cancelled: false,
                            error: Some(error),
                        },
                    };
                    let _ = out.tx.send(event);
                }
                Ok(Command::StartCapture(path)) => start_capture(path, &mut capture, out),
                Ok(Command::StopCapture) => stop_capture(&mut capture, out),
                Ok(Command::Dtr(_) | Command::Rts(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        return Ok(());
    };
    let mut buf = [0; 4096];
    let mut last_lines = LineStates::default();
    let mut next_line_poll = std::time::Instant::now();
    while !stop.load(Ordering::Acquire) {
        out.report_loss();
        if let Ok(command) = rx.try_recv() {
            match command {
                Command::Send(data) => {
                    let mut written = 0;
                    while written < data.len() && !stop.load(Ordering::Acquire) {
                        match port.write(&data[written..]) {
                            Ok(0) => {
                                return Err(format!("串口写入超时，已写入 {written} 字节"));
                            }
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                            Err(err) => {
                                return Err(format!("串口写入失败，已写入 {written} 字节：{err}"));
                            }
                        }
                    }
                    if written == data.len() {
                        out.data(true, data);
                    }
                }
                Command::SendFile(path) => {
                    let result = send_file(
                        path,
                        Some(&mut port),
                        stop,
                        file_cancelled,
                        &mut capture,
                        out,
                    );
                    let event = match result {
                        Ok(cancelled) => Event::FileFinished {
                            cancelled,
                            error: None,
                        },
                        Err(error) => Event::FileFinished {
                            cancelled: false,
                            error: Some(error),
                        },
                    };
                    let _ = out.tx.send(event);
                }
                Command::StartCapture(path) => start_capture(path, &mut capture, out),
                Command::StopCapture => stop_capture(&mut capture, out),
                Command::Dtr(enabled) => port
                    .write_data_terminal_ready(enabled)
                    .map_err(|err| format!("设置DTR失败：{err}"))?,
                Command::Rts(enabled) => port
                    .write_request_to_send(enabled)
                    .map_err(|err| format!("设置RTS失败：{err}"))?,
            }
        }
        if std::time::Instant::now() >= next_line_poll {
            let lines = LineStates {
                cts: port.read_clear_to_send().ok(),
                dsr: port.read_data_set_ready().ok(),
                ri: port.read_ring_indicator().ok(),
                cd: port.read_carrier_detect().ok(),
            };
            if lines != last_lines && out.tx.try_send(Event::Lines(lines)).is_ok() {
                last_lines = lines;
            }
            next_line_poll = std::time::Instant::now() + Duration::from_millis(250);
        }
        match port.read(&mut buf) {
            Ok(0) => return Err("串口已断开".into()),
            Ok(n) => {
                record_received(&mut capture, &buf[..n], out);
                out.data(false, buf[..n].to_vec());
            }
            Err(err)
                if matches!(
                    err.kind(),
                    ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(err) => return Err(format!("串口读取失败：{err}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback() -> Config {
        Config {
            port: None,
            baud: 115200,
            bits: 8,
            stop: 1,
            parity: 'N',
            flow: 'N',
        }
    }

    fn next(link: &Link) -> Event {
        link.events.recv_timeout(Duration::from_secs(2)).unwrap()
    }

    #[test]
    fn binary_loopback_preserves_order() {
        let link = open(loopback());
        assert!(matches!(next(&link), Event::Opened));
        link.send(vec![0, 255, 13]).unwrap();
        for sent in [true, false] {
            assert!(
                matches!(next(&link), Event::Data(tx, _, bytes) if sent == tx && bytes == [0, 255, 13])
            );
        }
    }

    #[test]
    fn loopback_reports_one_receive_record_per_send() {
        let link = open(loopback());
        assert!(matches!(next(&link), Event::Opened));
        link.send(b"Hello\r\n".to_vec()).unwrap();
        assert!(matches!(next(&link), Event::Data(true, _, bytes) if bytes == b"Hello\r\n"));
        assert!(matches!(next(&link), Event::Data(false, _, bytes) if bytes == b"Hello\r\n"));
        assert!(matches!(
            link.events.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn loopback_sends_file_in_order() {
        let path = std::env::temp_dir().join(format!("comtester-test-{}.bin", std::process::id()));
        std::fs::write(&path, [0, 255, 13, 10, 65]).unwrap();
        let link = open(loopback());
        assert!(matches!(next(&link), Event::Opened));
        link.send_file(path.clone()).unwrap();
        assert!(
            matches!(next(&link), Event::Data(true, _, bytes) if bytes == [0, 255, 13, 10, 65])
        );
        assert!(
            matches!(next(&link), Event::Data(false, _, bytes) if bytes == [0, 255, 13, 10, 65])
        );
        assert!(matches!(
            next(&link),
            Event::FileProgress { sent: 5, total: 5 }
        ));
        assert!(matches!(
            next(&link),
            Event::FileFinished {
                cancelled: false,
                error: None
            }
        ));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn loopback_records_received_bytes_to_file() {
        let path =
            std::env::temp_dir().join(format!("comtester-capture-{}.bin", std::process::id()));
        let link = open(loopback());
        assert!(matches!(next(&link), Event::Opened));
        link.start_capture(path.clone()).unwrap();
        assert!(matches!(
            next(&link),
            Event::CaptureState {
                active: true,
                error: None
            }
        ));
        link.send(vec![0, 13, 255]).unwrap();
        assert!(matches!(next(&link), Event::Data(true, _, _)));
        assert!(matches!(next(&link), Event::Data(false, _, _)));
        link.stop_capture().unwrap();
        assert!(matches!(
            next(&link),
            Event::CaptureState {
                active: false,
                error: None
            }
        ));
        assert_eq!(std::fs::read(&path).unwrap(), [0, 13, 255]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_config_is_terminal() {
        let link = open(Config {
            parity: 'X',
            ..loopback()
        });
        assert!(matches!(next(&link), Event::Error(msg) if msg.contains("校验")));
        assert!(link.send(vec![1]).is_err());
        assert!(matches!(
            link.events.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn overflow_counts_bytes_once() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut out = Output { tx, lost: 0 };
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
    fn bounded_send_and_drop() {
        let (commands, rx) = mpsc::sync_channel(1);
        let closed = Arc::new(AtomicBool::new(false));
        let link = Link {
            events: mpsc::channel().1,
            commands,
            file_cancelled: Arc::new(AtomicBool::new(false)),
            closed: closed.clone(),
        };
        assert!(link.send(vec![]).is_err());
        assert!(link.send(vec![0; MAX_SEND + 1]).is_err());
        link.send(vec![1; MAX_SEND]).unwrap();
        assert!(link.send(vec![2]).unwrap_err().contains("已满"));
        drop(link);
        assert!(closed.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(), Ok(Command::Send(data)) if data == vec![1; MAX_SEND]));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }
}
