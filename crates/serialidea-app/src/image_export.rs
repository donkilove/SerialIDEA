//! Export on a dedicated worker, retaining the exact visible trace and theme.
use crate::events::Sender;
use serialidea_core::settings::atomic_replace_bytes;
use serialidea_ui::Model;
use std::{
    path::PathBuf,
    thread::{self, JoinHandle},
};

#[derive(Default)]
pub struct ImageExport(Option<JoinHandle<()>>);

impl ImageExport {
    pub fn start(
        &mut self,
        m: &Model,
        sender: Sender,
        id: String,
        generation: u64,
        path: PathBuf,
    ) -> Result<(), String> {
        let tab = m.tab();
        if tab.id != id || tab.generation != generation {
            return Err("会话已改变，请重新选择导出文件".into());
        }
        if tab.trace.visible().samples.is_empty() {
            return Err("暂无可导出的波形数据".into());
        }
        if self.0.as_ref().is_some_and(|handle| !handle.is_finished()) {
            return Err("上一张波形图仍在导出，请稍候".into());
        }
        let encode = tab.trace.png_job(m.shell.light);
        let handle = thread::Builder::new()
            .name("wave-export".into())
            .spawn(move || {
                let result = encode()
                    .and_then(|image| {
                        atomic_replace_bytes(&path, &image).map_err(|e| e.to_string())
                    })
                    .map(|_| format!("已导出波形图 {}", path.display()))
                    .map_err(|e| format!("波形图导出失败 {e}"));
                let _ = sender.update(|queue| queue.messages.push(result));
            })
            .map_err(|e| format!("启动波形导出线程失败 {e}"))?;
        self.0 = Some(handle);
        Ok(())
    }
}

impl Drop for ImageExport {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            let _ = task.join();
        }
    }
}
