use crate::{
    events::{self, Sender},
    files, library, preferences,
};
use rune::{TextEdit, Tx, Waker};
use serialidea_core::{
    highlight,
    plotter::PlotProtocol,
    session::SessionManager,
    settings::{self, Settings, WorkbenchLayout},
    simulator::Simulator,
};
use serialidea_ui::{Action, Controller, Model, Status, Tab, Workbench};
use std::time::Duration;

pub struct Driver {
    manager: SessionManager,
    bus: Simulator,
    sender: Sender,
    next_id: u64,
    next_generation: u64,
    connected: Vec<String>,
    remember: Settings,
    preferences: Option<preferences::Store>,
}

pub fn workbench(isolated: bool) -> Workbench {
    let bus = if isolated {
        Simulator::default()
    } else {
        Simulator::alongside_hardware()
    };
    let manager = SessionManager::with_simulator(bus.clone());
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
    let ports = bus.virtual_ports();
    if cfg.port.is_empty() || isolated {
        cfg.port = "SIM:WAVE".into();
        cfg.frame_mode = 'N';
    }
    if isolated || (remember.port.is_empty() && layout == WorkbenchLayout::default()) {
        layout.plotter_open = true;
        layout.left_width = 262;
        layout.composer_height = 150;
        layout.plotter_height = 225;
    }
    let mut tab = Tab::new("s1".into(), cfg);
    if tab.cfg.port == "SIM:WAVE" {
        tab.trace.protocol = PlotProtocol::Text;
    }
    let prefs = if isolated {
        settings::NativePreferences::default()
    } else {
        settings::NativePreferences::load()
    };
    let mut model = Model {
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
        compiled: highlight::compile_highlight_rules(&highlights),
        highlights,
        highlighting: prefs.highlighting,
        highlight_revision: 0,
        note: String::new(),
        palette: None,
        picker: None,
        editor: None,
        current_sequence: 0,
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
        preferences: None,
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
        m.reveal_tab = true;
        m.picker = None;
        m.tab_mut().scroll_pending = true;
        m.editor = None;
    }

    fn choose(t: &mut Tab, port: String) {
        if port.starts_with("SIM:") {
            if t.cfg.port == "SIM:FLOAT" && port != "SIM:FLOAT" && t.cfg.view_mode == 'H' {
                t.cfg.view_mode = 'T';
            }
            if t.cfg.port == "SIM:FAST" && port != "SIM:FAST" && t.baud.text == "921600" {
                t.baud = TextEdit::new(&t.cfg.baud);
            }
            t.cfg.frame_mode = if matches!(&*port, "SIM:FLOAT" | "SIM:LOOP") {
                'R'
            } else {
                'N'
            };
            t.trace.protocol = match port.as_str() {
                "SIM:FLOAT" => PlotProtocol::JustFloat,
                "SIM:WAVE" => PlotProtocol::Text,
                _ => PlotProtocol::Auto,
            };
            if port == "SIM:FAST" && t.cfg.port != port {
                t.baud = TextEdit::new("921600");
            }
            if port == "SIM:FLOAT" {
                t.cfg.view_mode = 'H';
            }
        } else if t.virtual_port() {
            t.trace.protocol = PlotProtocol::Auto;
            t.cfg.frame_mode = 'I';
        }
        t.cfg.port = port;
        t.error.clear();
    }

    fn create_tab(&mut self, m: &mut Model) {
        let id = format!("s{}", self.next_id);
        self.next_id += 1;
        let port = m
            .ports
            .iter()
            .filter(|p| p.name.starts_with("SIM:"))
            .find(|p| !m.tabs.iter().any(|t| t.cfg.port == p.name))
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let mut tab = Tab::new(id, self.remember.clone());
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
        let cfg = t.config()?;
        if cfg.port.is_empty() {
            return Err("请先选择串口设备".into());
        }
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
        t.status = Status::Opening;
        t.error.clear();
        Ok(())
    }

    fn send(&self, t: &mut Tab, timed: bool) -> Result<(), String> {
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
        let bytes = t.encode()?;
        if timed {
            let ms = settings::parse_interval(t.interval.text.trim())
                .ok_or("间隔应为 1 到 3600000 ms")?;
            self.manager.start_auto_send(&t.id, bytes, ms)?;
        } else {
            self.manager.send(&t.id, bytes)?;
        }
        t.remember();
        t.error.clear();
        Ok(())
    }

    fn configure(&self, t: &mut Tab, enabled: bool, protocol: PlotProtocol) -> Result<(), String> {
        let snapshot = self.manager.configure_plotter(&t.id, enabled, protocol)?;
        if t.trace.protocol != protocol {
            t.trace.hidden.clear();
            t.trace.frozen = None;
            t.trace.cursor = None;
        }
        t.trace.protocol = protocol;
        t.trace.epoch = snapshot.plot_epoch;
        t.trace.series = snapshot.series;
        Ok(())
    }

    fn store(&mut self, m: &Model) -> Result<&mut preferences::Store, String> {
        if self.preferences.is_none() {
            self.preferences = Some(preferences::Store::new(m, self.sender.clone())?);
        }
        self.preferences
            .as_mut()
            .ok_or_else(|| "配置写入不可用".into())
    }

    fn save(&mut self, m: &mut Model) -> Result<(), String> {
        if !m.isolated {
            self.store(m)?.flush(m)?;
        }
        let t = m.tab();
        // Never replace a user's hardware port or its line settings with the demo device.
        let mut cfg = if t.virtual_port() || t.cfg.port.is_empty() {
            self.remember.clone()
        } else {
            t.cfg.clone()
        };
        if !t.virtual_port() && !t.cfg.port.is_empty() {
            cfg.baud = t.baud.text.to_string();
            cfg.frame_timeout_ms = t.timeout_ms()?;
            cfg.frame_header = t.header.text.to_string();
            cfg.frame_footer = t.footer.text.to_string();
            cfg.interval_ms = settings::parse_interval(t.interval.text.trim())
                .ok_or("间隔应为 1 到 3600000 ms")?;
        }
        cfg.presets = t.cfg.presets.clone();
        if !m.isolated && self.remember != cfg {
            cfg.save().map_err(|e| e.to_string())?;
        }
        self.remember = cfg;
        Ok(())
    }
}

impl Controller for Driver {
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

    fn poll(&mut self, m: &mut Model, _: &mut Tx) -> bool {
        if let Some(store) = &mut self.preferences
            && let Err(message) = store.observe(m)
        {
            m.note = message;
            self.preferences = None;
            return true;
        }
        self.sender.drain(m)
    }

    fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
        use Action::*;
        let plot = m.layout.plotter_open;
        match action {
            New => self.create_tab(m),
            Switch(i) => self.switch(m, i),
            Close(i) => {
                if i >= m.tabs.len() {
                    return Ok(());
                }
                let id = &m.tabs[i].id;
                self.manager.remove_session(id)?;
                self.connected.retain(|v| v != id);
                m.tabs.remove(i);
                if m.tabs.is_empty() {
                    self.create_tab(m);
                } else {
                    let index = if i < m.active {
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
                    self.manager.remove_session(&id)?;
                    self.connected.retain(|v| v != &id);
                    let was_virtual = m.tab().virtual_port();
                    // A new device must never inherit live automation or the old device's log.
                    if was_virtual && !port.starts_with("SIM:") {
                        *m.tab_mut() = Tab::new(id, self.remember.clone());
                    } else {
                        let t = m.tab_mut();
                        t.clear(0);
                        t.trace = serialidea_ui::Trace {
                            zoom: 2,
                            ..Default::default()
                        };
                        t.auto_reply = false;
                        t.hits.clear();
                        t.sequence = None;
                        t.reconnect_count = 0;
                    }
                }
                Self::choose(m.tab_mut(), port);
                m.picker = None;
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
                self.connect(m.tab_mut(), plot)?;
            }
            Plug | Restore(_) => {
                let (port, present) = match action {
                    Restore(name) => (name, true),
                    _ => {
                        let current = m.tab().cfg.port.as_str();
                        (current, !self.bus.online(current))
                    }
                };
                self.bus.set_online(port, present)?;
                if m.isolated {
                    m.ports = self.manager.refresh_ports_now();
                } else {
                    self.handle(m, Refresh)?;
                }
            }
            Send => self.send(m.tab_mut(), false)?,
            AutoSend => self.send(m.tab_mut(), true)?,
            AutoReply => {
                let t = m.tab_mut();
                self.manager.set_session_auto_reply(&t.id, !t.auto_reply)?;
                t.auto_reply = !t.auto_reply;
            }
            ResetHits => {
                self.manager.reset_auto_reply_hits(&m.tab().id)?;
                m.tab_mut().hits.clear();
            }
            Sequence(i) => {
                if !m.tab().connected() {
                    return Err("请先连接串口".into());
                }
                let sequence = m.sequences.get(i).ok_or("请选择指令序列")?.clone();
                self.manager.start_sequence(&m.tab().id, sequence)?;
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
                t.trace.series = Default::default();
                t.trace.frozen = None;
                t.trace.cursor = None;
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
            File(task, id, generation, path) => {
                files::run(&self.manager, &self.sender, m, task, id, generation, path)?
            }
            CancelFile => self.manager.cancel_file(&m.tab().id)?,
            StopCapture => self.manager.stop_capture(&m.tab().id)?,
            Save => self.save(m)?,
            StoreSlot(index) => {
                let payload = m.tab().input.text.to_string();
                if payload.len() > 64 * 1024 {
                    return Err("快捷槽内容最多 64 KiB".into());
                }
                for tab in &mut m.tabs {
                    tab.cfg.presets[index] = payload.clone();
                }
                self.save(m)?;
                m.note = format!("已保存到快捷槽 {}", index + 1);
            }
            Slot(index, direct) => {
                let payload = m.tab().cfg.presets[index].clone();
                if payload.is_empty() {
                    return Err("该槽位为空，可从指令库保存发送内容".into());
                }
                m.tab_mut().input.replace_text_recorded(payload);
                m.tab_mut().history_pos = None;
                m.layout.composer_open = true;
                if direct {
                    self.send(m.tab_mut(), false)?;
                }
            }
            a => library::handle(&self.manager, m, a)?,
        }
        Ok(())
    }
}
