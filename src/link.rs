use chrono::{DateTime, Local};
use serialport::{DataBits, Parity, SerialPort, StopBits};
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
}

#[derive(Debug)]
pub enum Event {
    Opened,
    Data(bool, DateTime<Local>, Vec<u8>),
    /// Bytes omitted from the display queue, including TX and RX.
    Lost(usize),
    Error(String),
}

pub struct Link {
    pub events: Receiver<Event>,
    commands: SyncSender<Vec<u8>>,
    closed: Arc<AtomicBool>,
}

impl Link {
    /// A successful enqueue is not a write confirmation. Wait for TX data.
    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        if data.is_empty() || data.len() > MAX_SEND {
            return Err(format!("单次发送长度应为 1 至 {MAX_SEND} 字节"));
        }
        self.commands.try_send(data).map_err(|err| match err {
            TrySendError::Full(_) => "发送队列已满，请稍后重试".into(),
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
    let closed = Arc::new(AtomicBool::new(false));
    let stop = closed.clone();
    let mut output = Output {
        tx: tx.clone(),
        lost: 0,
    };
    let worker = thread::Builder::new()
        .name("serial-io".into())
        .spawn(move || {
            let result = run(config, &rx, &stop, &mut output);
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
        .timeout(POLL)
        .open()
        .map(Some)
        .map_err(|err| format!("无法打开 {name}：{err}"))
}

fn run(
    config: Config,
    rx: &Receiver<Vec<u8>>,
    stop: &AtomicBool,
    out: &mut Output,
) -> Result<(), String> {
    let connection = connect(config)?;
    if out.tx.send(Event::Opened).is_err() {
        return Ok(());
    }
    let Some(mut port) = connection else {
        while !stop.load(Ordering::Acquire) {
            out.report_loss();
            match rx.recv_timeout(POLL) {
                Ok(data) => {
                    out.data(true, data.clone());
                    // The loopback is a byte-for-byte transport, so report one
                    // receive packet for each successful send command.
                    out.data(false, data);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        return Ok(());
    };
    let mut buf = [0; 4096];
    while !stop.load(Ordering::Acquire) {
        out.report_loss();
        if let Ok(data) = rx.try_recv() {
            let mut written = 0;
            while written < data.len() && !stop.load(Ordering::Acquire) {
                match port.write(&data[written..]) {
                    Ok(0) => return Err(format!("串口写入超时，已写入 {written} 字节")),
                    Ok(n) => written += n,
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    Err(err) => return Err(format!("串口写入失败，已写入 {written} 字节：{err}")),
                }
            }
            if written == data.len() {
                out.data(true, data);
            }
        }
        match port.read(&mut buf) {
            Ok(0) => return Err("串口已断开".into()),
            Ok(n) => out.data(false, buf[..n].to_vec()),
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
            closed: closed.clone(),
        };
        assert!(link.send(vec![]).is_err());
        assert!(link.send(vec![0; MAX_SEND + 1]).is_err());
        link.send(vec![1; MAX_SEND]).unwrap();
        assert!(link.send(vec![2]).unwrap_err().contains("已满"));
        drop(link);
        assert!(closed.load(Ordering::Acquire));
        assert_eq!(rx.try_recv().unwrap(), vec![1; MAX_SEND]);
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}
