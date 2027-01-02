use crate::{
    events::{self, Sender},
    files, library, preferences, replay,
};
use rune::{TextEdit, Tx, Waker};
use serialidea_core::{
    plotter::PlotProtocol,
    session::SessionManager,
    settings::{self, Settings, WorkbenchLayout},
    simulator::Simulator,
};
use serialidea_ui::{Action, Controller, Highlights, Model, Status, Tab, Workbench};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transmission {
    Manual,
    Preset,
    Timed,
}

pub struct Driver {
    manager: SessionManager,
    bus: Option<Simulator>,
    sender: Sender,
    next_id: u64,
    next_generation: u64,
    connected: Vec<String>,
    remember: Settings,
    draft: Option<preferences::DeviceDraft>,
    preferences: Option<preferences::Store>,
    replay: Option<replay::Job>,
    image: crate::image_export::ImageExport,
    files: files::Jobs,
    caption: Option<(String, Status)>,
}

pub fn workbench(isolated: bool) -> Workbench {
    let (bus, manager, ports) = if isolated {
        let bus = Simulator::default();
        let manager = SessionManager::with_simulator(bus.clone());
        let ports = bus.virtual_ports();
        (Some(bus), manager, ports)
    } else {
        (None, SessionManager::default(), Vec::new())
    };
    let (mut cfg, mut layout, rules, commands, sequences, highlights) = if isolated {
        (
            Settings::default(),
            WorkbenchLayout::default(),
            settings::default_auto_replies(),
            settings::default_commands(),
            settings::default_sequences(),
            settings::default_highlights(),
        )
    } else {
        (
            Settings::load(),
            settings::load_layout(),
            settings::load_auto_replies(),
            settings::load_commands(),
            settings::load_sequences(),
            settings::load_highlights(),
        )
    };
    let remember = cfg.clone();
    if isolated {
        cfg.port = "SIM:WAVE".into();
        cfg.frame_mode = 'N';
    } else if cfg.port.starts_with("SIM:") {
        cfg.port.clear();
    }
    if isolated || (remember.port.is_empty() && layout == WorkbenchLayout::default()) {
        layout.plotter_open = true;
        layout.left_width = 262;
        layout.composer_height = 150;
        layout.plotter_height = 225;
    }
    let prefs = if isolated {
        settings::NativePreferences::default()
    } else {
        settings::NativePreferences::load()
    };
    let highlight_defaults = Highlights::new(highlights, prefs.highlighting);
    let mut tab = Tab::with_highlights("s1".into(), cfg, highlight_defaults.clone());
    if tab.cfg.port == "SIM:WAVE" {
        tab.trace.protocol = PlotProtocol::Text;
    }
    let mut model = Model {
        replay_name: None,
        replay_loading: false,
        inspection: Default::default(),
        shell: Default::default(),
        skipped_batches: 0,
        tabs: vec![tab],
        active: 0,
        reveal_tab: false,
        ports,
        isolated,
        layout,
        commands,
        rules,
        sequences,
        highlight_defaults,
        note: String::new(),
        palette: None,
        picker: None,
        editor: None,
        highlight_filter: None,
        group_rename: None,
        reply_group: None,
        current_sequence: 0,
        sequence_detail: false,
        advanced: prefs.advanced,
    };
    model.shell.light = prefs.light;
    let driver = Driver {
        manager,
        bus,
        sender: Sender::default(),
        next_id: 2,
        next_generation: 1,
        connected: Vec::new(),
        remember,
        draft: preferences::DeviceDraft::read(model.tab()),
        preferences: None,
        replay: None,
        image: Default::default(),
        files: Default::default(),
        caption: None,
    };
    Workbench {
        model,
        driver: Box::new(driver),
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.manager.stop_port_monitor();
        for id in &self.connected {
            let _ = self.manager.remove_session(id);
        }
    }
}

impl Driver {
    fn switch(&mut self, m: &mut Model, index: usize) {
        if index >= m.tabs.len() {
            return;
        }
        if index != m.active && m.active < m.tabs.len() {
            m.tab_mut().input.cancel_composition();
            m.tab_mut().search.cancel_composition();
        }
        m.active = index;
        self.draft = preferences::DeviceDraft::read(m.tab());
        m.reveal_tab = true;
        m.picker = None;
        m.shell.dismiss_popup();
        m.tab_mut().scroll_pending = true;
        m.editor = None;
    }

    fn choose(t: &mut Tab, port: String) {
        const QUERY: &str = "01 03 00 00 00 0A";
        let binary = |name: &str| {
            matches!(
                name,
                "SIM:FLOAT" | "SIM:MODBUS" | "SIM:NOISE" | "SIM:REPLAY"
            )
        };
        let fast = |name: &str| matches!(name, "SIM:FAST" | "SIM:BURST" | "SIM:REPLAY");
        if t.cfg.port == port {
            t.error.clear();
            return;
        }
        if port.starts_with("SIM:") {
            if binary(&t.cfg.port) && t.cfg.view_mode == 'H' {
                t.cfg.view_mode = 'T';
            }
            if fast(&t.cfg.port) && t.baud.text == "921600" {
                t.baud = TextEdit::new(&t.cfg.baud);
            }
            if t.cfg.port == "SIM:MODBUS" {
                if t.input.text == QUERY {
                    t.input = TextEdit::default();
                }
                t.cfg.send_mode = 'T';
                t.cfg.ending = 1;
                t.cfg.checksum = 'N';
            }
            t.cfg.frame_mode = if binary(&port) || port == "SIM:LOOP" {
                'R'
            } else {
                'N'
            };
            t.trace.protocol = match port.as_str() {
                "SIM:FLOAT" => PlotProtocol::JustFloat,
                "SIM:WAVE" => PlotProtocol::Text,
                _ => PlotProtocol::Auto,
            };
            if fast(&port) {
                t.baud = TextEdit::new("921600");
            }
            if binary(&port) {
                t.cfg.view_mode = 'H';
            }
            if port == "SIM:MODBUS" {
                t.cfg.send_mode = 'H';
                t.cfg.ending = 0;
                t.cfg.checksum = 'C';
                t.header = TextEdit::default();
                t.footer = TextEdit::default();
                if t.input.text.is_empty() {
                    t.input = TextEdit::new(QUERY);
                }
            }
        } else if t.virtual_port() {
            t.trace.protocol = PlotProtocol::Auto;
            t.cfg.frame_mode = 'I';
        }
        t.change_device();
        t.cfg.port = port;
        t.error.clear();
    }

    fn create_tab(&mut self, m: &mut Model) {
        let id = format!("s{}", self.next_id);
        self.next_id += 1;
        let port = m
            .ports
            .iter()
            .filter(|p| !m.isolated || p.name.starts_with("SIM:"))
            .filter(|p| !m.tabs.iter().any(|t| t.cfg.port == p.name))
            .min_by_key(|p| p.name.starts_with("SIM:"))
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let mut tab = Tab::with_highlights(id, self.remember.clone(), m.highlight_defaults.clone());
        Self::choose(&mut tab, port);
        m.tabs.push(tab);
        self.switch(m, m.tabs.len() - 1);
    }

    fn connect(&mut self, t: &mut Tab, plot: bool) -> Result<(), String> {
        if t.status != Status::Closed {
            self.manager.disconnect(&t.id)?;
            events::offline(t);
            t.generation = 0;
            t.error.clear();
            return Ok(());
        }
        if t.cfg.port == "SIM:REPLAY" && self.replay.is_some() {
            return Err("正在读取抓包文件，请稍候".into());
        }
        let cfg = t.config()?;
        if cfg.port.is_empty() {
            return Err("请先选择串口设备".into());
        }
        t.cfg.baud = cfg.baud.to_string();
        let generation = self.next_generation;
        self.next_generation += 1;
        self.manager.set_session_encoding(&t.id, t.encoding())?;
        self.manager.set_session_auto_reply(&t.id, t.auto_reply)?;
        self.manager
            .configure_plotter(&t.id, plot, t.trace.protocol)?;
        let sender = self.sender.clone();
        self.manager.connect(
            t.id.clone(),
            generation,
            cfg,
            false,
            t.cfg.auto_reconnect,
            move |batch| sender.push(batch),
        )?;
        if !self.connected.contains(&t.id) {
            self.connected.push(t.id.clone());
        }
        t.generation = generation;
        t.pending_text = None;
        t.status = Status::Opening;
        t.error.clear();
        Ok(())
    }

    fn send(&self, t: &mut Tab, source: Transmission) -> Result<(), String> {
        let timed = source == Transmission::Timed;
        if !t.connected() {
            return Err("请先连接串口".into());
        }
        if timed && t.auto_send {
            return self.manager.stop_auto_send(&t.id);
        }
        if t.file.is_some() || t.running {
            return Err("文件发送或序列执行中".into());
        }
        if t.input.is_composing() {
            return Ok(());
        }
        // A direct preset has its own wire format. The legacy client applied
        // the manual header, footer and escapes only to the editable draft.
        let bytes = if source == Transmission::Preset {
            serialidea_core::codec::encode(
                &t.input.text,
                t.cfg.send_mode,
                t.cfg.checksum,
                t.cfg.ending,
            )?
        } else {
            t.encode()?
        };
        if timed {
            let ms = settings::parse_interval(t.interval.text.trim())
                .ok_or("间隔应为 1 到 3600000 ms")?;
            self.manager.start_auto_send(&t.id, bytes, ms)?;
        } else {
            self.manager.send(&t.id, bytes)?;
            t.remember();
        }
        t.error.clear();
        Ok(())
    }

    fn configure(&self, t: &mut Tab, enabled: bool, protocol: PlotProtocol) -> Result<(), String> {
        let snapshot = self.manager.configure_plotter(&t.id, enabled, protocol)?;
        if t.trace.protocol != protocol {
            t.trace.reset_plot_view();
        }
        t.trace.protocol = protocol;
        t.trace.epoch = snapshot.plot_epoch;
        t.trace.limited = snapshot.limited;
        t.trace.series = snapshot.series;
        Ok(())
    }

    fn cancel_replay(&mut self, m: &mut Model, id: &str) {
        if self.replay.as_ref().is_some_and(|job| job.session_id == id) {
            self.replay = None;
            m.replay_loading = false;
        }
    }

    fn poll_replay(&mut self, m: &mut Model) -> bool {
        let Some(data) = self.replay.as_ref().and_then(replay::Job::poll) else {
            return false;
        };
        let Some(job) = self.replay.take() else {
            return false;
        };
        m.replay_loading = false;
        let Some(t) = m.tabs.iter_mut().find(|t| {
            t.id == job.session_id && t.cfg.port == "SIM:REPLAY" && t.status == Status::Closed
        }) else {
            return true;
        };
        let result = data.and_then(|bytes| {
            self.bus
                .as_ref()
                .ok_or_else(|| "当前未启用模拟模式".to_string())?
                .set_replay_bytes(bytes)
        });
        match result {
            Ok(()) => {
                m.replay_name = Some(job.name);
                if job.auto_connect
                    && let Err(e) = self.connect(t, m.layout.plotter_open)
                {
                    t.error = e;
                }
            }
            Err(e) => t.error = e,
        }
        true
    }

    fn store(&mut self, m: &Model) -> Result<&mut preferences::Store, String> {
        if self.preferences.is_none() {
            self.preferences = Some(preferences::Store::new(m, self.sender.clone())?);
        }
        self.preferences
            .as_mut()
            .ok_or_else(|| "配置写入不可用".into())
    }

    fn observe_device(&mut self, m: &Model, explicit: bool) -> Result<(), String> {
        if m.isolated {
            return Ok(());
        }
        let t = m.tab();
        let unchanged = self.draft.as_ref().is_some_and(|last| last.matches(t));
        if !explicit && unchanged {
            return Ok(());
        }
        let Some(draft) = preferences::DeviceDraft::read(t) else {
            self.draft = None;
            return Ok(());
        };
        let (next, invalid) = draft.settings(&self.remember);
        if !unchanged && self.remember != next {
            self.store(m)?.device(&next)?;
            self.remember = next;
        }
        self.draft = Some(draft);
        if explicit && !invalid.is_empty() {
            return Err(format!("{}输入无效，已保留上次有效值", invalid.join("、")));
        }
        Ok(())
    }

    fn save(&mut self, m: &mut Model) -> Result<(), String> {
        if !m.isolated {
            let result = self.observe_device(m, true);
            self.store(m)?.flush(m)?;
            result?;
        }
        Ok(())
    }
}

impl Controller for Driver {
    fn suspend(&mut self, m: &mut Model) -> bool {
        self.replay = None;
        m.replay_loading = false;
        m.palette = None;
        m.picker = None;
        m.active = m.active.min(m.tabs.len().saturating_sub(1));
        // Use the driver registry. The view may have failed mid-tab removal.
        let mut stopped = true;
        for id in &self.connected {
            if self.manager.disconnect(id).is_err() {
                stopped = false;
            }
        }
        for t in &mut m.tabs {
            // Invalidate any enqueued callbacks, including pending file jobs.
            t.generation = 0;
            t.auto_reply = false;
            t.change_device();
            events::offline(t);
        }
        stopped
    }

    fn setup(&mut self, m: &mut Model, wake: Waker) -> Result<(), String> {
        self.sender.attach(wake);
        if !m.isolated
            && let Err(message) = self.store(m)
        {
            m.note = message;
        }
        let tx = self.sender.clone();
        let interval = if m.isolated {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(2)
        };
        self.manager
            .start_port_monitor(interval, move |ports| tx.ports(ports))
    }

    fn poll(&mut self, m: &mut Model, tx: &mut Tx) -> bool {
        if let Err(message) = self.observe_device(m, false) {
            m.note = message;
            return true;
        }
        if let Some(store) = &mut self.preferences
            && let Err(message) = store.observe(m)
        {
            m.note = message;
            self.preferences = None;
            return true;
        }
        let replay = self.poll_replay(m);
        let changed = self.sender.drain(m);
        let t = m.tab();
        if self
            .caption
            .as_ref()
            .is_none_or(|(name, status)| *name != t.cfg.port || *status != t.status)
        {
            let port = if t.cfg.port.is_empty() {
                "未选择端口"
            } else {
                t.cfg.port.as_str()
            };
            tx.set_title(format!("SerialIDEA · {port} · {}", t.status.label()));
            self.caption = Some((t.cfg.port.clone(), t.status));
            return true;
        }
        changed || replay
    }

    fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
        use Action::*;
        let plot = m.layout.plotter_open;
        // Rune may route several inputs before the next poll. Remember the
        // outgoing form while its tab and device still exist.
        if matches!(
            action,
            New | Switch(_) | Close(_) | Choose(_) | StoreSlot(_)
        ) && let Err(e) = self.observe_device(m, false)
        {
            m.note = e;
        }
        match action {
            New => self.create_tab(m),
            Switch(i) => self.switch(m, i),
            Close(i) => {
                if i >= m.tabs.len() {
                    return Ok(());
                }
                let id = m.tabs[i].id.clone();
                self.manager.remove_session(&id)?;
                self.cancel_replay(m, &id);
                self.connected.retain(|v| v != &id);
                m.tabs.remove(i);
                if m.tabs.is_empty() {
                    self.create_tab(m);
                } else {
                    let index = if i <= m.active && m.active > 0 {
                        m.active - 1
                    } else {
                        m.active.min(m.tabs.len() - 1)
                    };
                    self.switch(m, index);
                }
            }
            Choose(port) => {
                if m.tab().status != Status::Closed {
                    return Err("断开后才能切换串口".into());
                }
                if !m.ports.iter().any(|p| p.name == port) {
                    return Err("设备不可用".into());
                }
                if m.tab().cfg.port != port {
                    let id = m.tab().id.clone();
                    // Retain the core log as well as the UI rows. A failed
                    // open of the new port must still allow a byte-exact export.
                    self.manager.disconnect(&id)?;
                    self.cancel_replay(m, &id);
                    let t = m.tab_mut();
                    if t.auto_reply {
                        self.manager.set_session_auto_reply(&id, false)?;
                    }
                    t.auto_reply = false;
                    t.hit_epoch = self.manager.reset_auto_reply_hits_epoch(&id)?;
                    t.hits.clear();
                    t.sequence = None;
                    t.reconnect_count = 0;
                    if t.virtual_port() && !port.starts_with("SIM:") {
                        t.restore_hardware_form(self.remember.clone());
                    }
                }
                Self::choose(m.tab_mut(), port);
                self.observe_device(m, false)?;
                m.picker = None;
                m.shell.dismiss_popup();
            }
            LoadReplay(id, path, auto_connect) => {
                if m.tab().id != id || m.tab().cfg.port != "SIM:REPLAY" {
                    return Err("会话已改变，请重新选择抓包文件".into());
                }
                if self.replay.is_some()
                    || m.tabs
                        .iter()
                        .any(|t| t.cfg.port == "SIM:REPLAY" && t.status != Status::Closed)
                {
                    return Err("请先结束当前回放".into());
                }
                self.replay = Some(replay::Job::start(
                    id,
                    path,
                    auto_connect,
                    self.sender.clone(),
                )?);
                m.replay_loading = true;
                m.tab_mut().error.clear();
            }
            Refresh => {
                let manager = self.manager.clone();
                let tx = self.sender.clone();
                std::thread::spawn(move || {
                    let _ = tx.ports(manager.refresh_ports_now());
                });
            }
            Connect => {
                m.picker = None;
                m.shell.dismiss_popup();
                self.connect(m.tab_mut(), plot)?;
            }
            Plug | Restore(_) => {
                let Some(bus) = &self.bus else {
                    return Err("当前未启用模拟模式".into());
                };
                let (port, present) = match action {
                    Restore(name) => (name, true),
                    _ => {
                        let current = m.tab().cfg.port.as_str();
                        (current, !bus.online(current))
                    }
                };
                bus.set_online(port, present)?;
                if m.isolated {
                    m.ports = self.manager.refresh_ports_now();
                } else {
                    self.handle(m, Refresh)?;
                }
            }
            Send => self.send(m.tab_mut(), Transmission::Manual)?,
            AutoSend => self.send(m.tab_mut(), Transmission::Timed)?,
            AutoReply => {
                let t = m.tab_mut();
                self.manager.set_session_auto_reply(&t.id, !t.auto_reply)?;
                t.auto_reply = !t.auto_reply;
            }
            ResetHits => {
                m.tab_mut().hit_epoch = self.manager.reset_auto_reply_hits_epoch(&m.tab().id)?;
                m.tab_mut().hits.clear();
            }
            Sequence(i) => {
                if !m.tab().connected() {
                    return Err("请先连接串口".into());
                }
                let sequence = m.sequences.get(i).ok_or("请选择指令序列")?.clone();
                self.manager.start_sequence(&m.tab().id, sequence)?;
                m.current_sequence = i;
                m.sequence_detail = true;
                m.tab_mut().running = true;
            }
            StopSequence => self.manager.stop_sequence(&m.tab().id)?,
            Reconnect => {
                let t = m.tab_mut();
                self.manager
                    .set_session_auto_reconnect(&t.id, !t.cfg.auto_reconnect)?;
                t.cfg.auto_reconnect = !t.cfg.auto_reconnect;
            }
            Line(dtr) => {
                let t = m.tab_mut();
                if !t.connected() {
                    return Err("请先连接串口".into());
                }
                let on = if dtr { &mut t.dtr } else { &mut t.rts };
                self.manager.set_line(&t.id, dtr, !*on)?;
                *on = !*on;
            }
            Baud => {
                let baud = m
                    .tab()
                    .baud
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or("请输入有效波特率")?;
                let status = m.tab().status;
                if status == Status::Opening {
                    return Err("串口连接中，请稍后再切换波特率".into());
                }
                if status != Status::Closed {
                    let id = m.tab().id.clone();
                    self.manager.set_baud_rate(&id, baud)?;
                }
                let t = m.tab_mut();
                t.cfg.baud = baud.to_string();
                t.baud = TextEdit::new(&t.cfg.baud);
                t.error.clear();
                self.observe_device(m, false)?;
            }
            Frame(mode) => {
                let t = m.tab_mut();
                let timeout = t.timeout_ms()?;
                self.manager.set_framing(&t.id, mode, timeout)?;
                t.cfg.frame_mode = mode;
                t.cfg.frame_timeout_ms = timeout;
            }
            Encoding => {
                let t = m.tab_mut();
                t.cfg.text_encoding = if t.cfg.text_encoding == "utf-8" {
                    "gb18030"
                } else {
                    "utf-8"
                }
                .into();
                self.manager.set_session_encoding(&t.id, t.encoding())?;
            }
            Clear => {
                let epoch = self.manager.clear_log(&m.tab().id)?;
                m.tab_mut().clear(epoch);
            }
            ClearPlot => {
                let t = m.tab_mut();
                t.trace.epoch = self.manager.clear_plotter(&t.id)?;
                t.trace.limited = false;
                t.trace.series = Default::default();
                t.trace.reset_plot_view();
            }
            Protocol(p) => self.configure(m.tab_mut(), plot, p)?,
            SetPlot(on) => {
                for t in &mut m.tabs {
                    if t.generation != 0 {
                        self.configure(t, on, t.trace.protocol)?;
                    }
                }
                m.layout.plotter_open = on;
            }
            PlotImage(id, generation, path) => {
                self.image
                    .start(m, self.sender.clone(), id, generation, path)?;
                m.note = "正在导出波形图…".into();
            }
            File(task, id, generation, path) => self.files.run(
                &self.manager,
                &self.sender,
                m,
                files::Request {
                    task,
                    id,
                    generation,
                    path,
                },
            )?,
            CancelFile => self.manager.cancel_file(&m.tab().id)?,
            StopCapture => self.manager.stop_capture(&m.tab().id)?,
            Save => self.save(m)?,
            UseCommand(index, direct) => {
                if index >= m.commands.len() {
                    return Err("指令不存在，请重新选择".into());
                }
                m.use_command(index);
                m.tab_mut().error.clear();
                if direct {
                    self.send(m.tab_mut(), Transmission::Preset)?;
                }
            }
            StoreSlot(index) => {
                let payload = m.tab().input.text.to_string();
                if payload.is_empty() {
                    return Err("发送内容为空，无法保存预设".into());
                }
                if payload.len() > 64 * 1024 {
                    return Err("快捷槽内容最多 64 KiB".into());
                }
                let mut next = self.remember.clone();
                *next.presets.get_mut(index).ok_or("快捷槽编号无效")? = payload;
                // Unbind any command previously attached to this slot so the
                // saved draft takes effect immediately.
                let slot_num = index.checked_add(1).and_then(|n| u8::try_from(n).ok());
                let mut commands_changed = false;
                let mut next_commands = m.commands.clone();
                for cmd in &mut next_commands {
                    if slot_num.is_some() && cmd.shortcut_slot == slot_num {
                        cmd.shortcut_slot = None;
                        commands_changed = true;
                    }
                }
                if !m.isolated {
                    // Drain pending device changes before writing the shared
                    // INI. A delayed worker must never restore an old slot.
                    self.store(m)?.flush(m)?;
                    next.save().map_err(|e| format!("保存快捷槽失败 {e}"))?;
                    if commands_changed {
                        settings::save_commands(&next_commands)
                            .map_err(|e| format!("更新指令快捷键失败：{e}"))?;
                    }
                }
                if commands_changed {
                    m.commands = next_commands;
                }
                self.remember = next;
                for tab in &mut m.tabs {
                    tab.cfg.presets.clone_from(&self.remember.presets);
                }
                self.draft = preferences::DeviceDraft::read(m.tab());
                m.note = format!("已保存到快捷槽 {}", index + 1);
            }
            ClearSlot(index) => {
                let slot_num = index.checked_add(1).and_then(|n| u8::try_from(n).ok());
                let mut next = self.remember.clone();
                let preset = next.presets.get_mut(index).ok_or("快捷槽编号无效")?;
                let preset_had = !preset.is_empty();
                preset.clear();
                let mut next_commands = m.commands.clone();
                let mut unbound = false;
                for cmd in &mut next_commands {
                    if slot_num.is_some() && cmd.shortcut_slot == slot_num {
                        cmd.shortcut_slot = None;
                        unbound = true;
                    }
                }
                if !preset_had && !unbound {
                    m.note = format!("快捷槽 {} 已为空", index + 1);
                    return Ok(());
                }
                if !m.isolated {
                    if preset_had {
                        self.store(m)?.flush(m)?;
                        next.save().map_err(|e| format!("清除快捷槽失败 {e}"))?;
                    }
                    if unbound {
                        settings::save_commands(&next_commands)
                            .map_err(|e| format!("解除指令快捷键失败：{e}"))?;
                    }
                }
                if unbound {
                    m.commands = next_commands;
                }
                if preset_had {
                    self.remember = next;
                    for tab in &mut m.tabs {
                        tab.cfg.presets.clone_from(&self.remember.presets);
                    }
                    self.draft = preferences::DeviceDraft::read(m.tab());
                }
                m.note = format!("已清除快捷槽 {}", index + 1);
            }
            Slot(index, direct) => {
                if let Some((cmd_idx, cmd)) = m.bound_command_for_slot(index) {
                    let cmd_name = cmd.name.clone();
                    m.use_command(cmd_idx);
                    m.tab_mut().error.clear();
                    if direct {
                        self.send(m.tab_mut(), Transmission::Preset)?;
                    } else {
                        m.note = format!("已载入快捷指令 #{} · {cmd_name}", index + 1);
                    }
                    return Ok(());
                }
                let payload = m
                    .tab()
                    .cfg
                    .presets
                    .get(index)
                    .ok_or("快捷槽编号无效")?
                    .clone();
                if payload.is_empty() {
                    return Err("该槽位为空，可右键保存或从指令库绑定快捷键".into());
                }
                m.tab_mut().replace_payload(payload);
                m.layout.composer_open = true;
                if direct {
                    self.send(m.tab_mut(), Transmission::Preset)?;
                } else {
                    m.note = format!("已载入快捷槽 {}", index + 1);
                }
            }
            a => library::handle(&self.manager, m, a)?,
        }
        Ok(())
    }
}
