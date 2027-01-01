//! Read raw RX captures on a worker. The UI installs the resulting bounded
//! buffer on the original virtual device only after checking its owner again.
use crate::events::Sender;
use serialidea_core::simulator::Simulator;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

pub struct Job {
    pub session_id: String,
    pub name: String,
    pub auto_connect: bool,
    result: Receiver<Result<Vec<u8>, String>>,
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("无法打开抓包文件 {e}"))?;
    let info = file
        .metadata()
        .map_err(|e| format!("无法读取文件信息 {e}"))?;
    if !info.is_file() {
        return Err("请选择普通的 RX 抓包文件".into());
    }
    let limit = Simulator::MAX_REPLAY_BYTES as u64;
    if info.len() > limit {
        return Err("抓包回放最多支持 8 MiB".into());
    }
    let mut data = Vec::with_capacity(info.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("读取抓包文件失败 {e}"))?;
    if data.is_empty() {
        return Err("抓包文件为空".into());
    }
    if data.len() > Simulator::MAX_REPLAY_BYTES {
        return Err("抓包回放最多支持 8 MiB".into());
    }
    Ok(data)
}

impl Job {
    pub fn start(
        session_id: String,
        path: PathBuf,
        auto_connect: bool,
        sender: Sender,
    ) -> Result<Self, String> {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (tx, result) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("capture-replay".into())
            .spawn(move || {
                if tx.send(read(&path)).is_ok() {
                    sender.notify();
                }
            })
            .map_err(|e| format!("无法启动回放读取线程 {e}"))?;
        Ok(Self {
            session_id,
            name,
            auto_connect,
            result,
        })
    }

    pub fn poll(&self) -> Option<Result<Vec<u8>, String>> {
        match self.result.try_recv() {
            Ok(data) => Some(data),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("抓包读取线程已退出".into())),
        }
    }
}
