//! Fixed-time scenes exercise the same packet, text highlighter and plot decoder
//! as interactive sessions. Live integrations use the virtual driver instead.
use serde::Deserialize;
use serialidea_core::{
    codec::Packet,
    plotter::{PlotProtocol, PlotterState},
    simulator::wave_sample,
};
use serialidea_ui::{Action, Status, Workbench};

type Scene = (&'static str, fn(&mut Workbench));
pub const SCENES: &[Scene] = &[
    ("empty", |_| {}),
    ("dashboard", dashboard),
    ("fast", fast),
    ("inspector", inspector),
    ("sessions", sessions),
    ("reply", reply),
    ("live", |s| s.dispatch(Action::Connect)),
    ("live-all", |s| super::start_demo(s, "all")),
    ("live-fast", |s| super::start_demo(s, "fast")),
    ("offline", offline),
];
#[derive(Deserialize)]
struct Record {
    tx: bool,
    data: String,
}

fn insert(s: &mut Workbench, seq: u64, tx: bool, bytes: Vec<u8>) {
    let t = s.model.tab_mut();
    if tx {
        t.counter.tx += bytes.len() as u64;
    } else {
        t.counter.rx += bytes.len() as u64;
    }
    let ms = seq * 20;
    t.push(Packet {
        id: seq + 1,
        time: format!(
            "14:{:02}:{:02}.{:03}",
            32 + ms / 60000,
            ms / 1000 % 60,
            ms % 1000
        ),
        tx,
        bytes,
    });
}

fn dashboard(s: &mut Workbench) {
    let mut plot = PlotterState::new(true, PlotProtocol::Text);
    let input: Vec<Record> = serde_json::from_str(include_str!("../fixtures/serial.json")).unwrap();
    let mut n = 0;
    for i in 0..240 {
        if i == 234 {
            for item in &input {
                insert(s, n, item.tx, item.data.as_bytes().to_vec());
                n += 1;
            }
        }
        let [a, b, c] = wave_sample(i);
        let line = format!("CH1={a:.2},CH2={b:.2},CH3={c:.2}\r\n");
        insert(s, n, false, line.into_bytes());
        let last = s.model.tab().packets.back().unwrap();
        plot.push_rx(&last.time, &last.bytes);
        n += 1;
    }
    let t = s.model.tab_mut();
    t.status = Status::Open;
    t.counter.rx_rate = 1500;
    t.trace.series = plot.snapshot().series;
    t.trace.protocol = PlotProtocol::Text;
    t.input = rune::TextEdit::new("AT+GMR");
    t.lines.cd = Some(true);
}

fn fast(s: &mut Workbench) {
    s.dispatch(Action::Choose("SIM:FAST".into()));
    s.model.layout.plotter_open = false;
    for i in 0..4096 {
        let level = match i % 13 {
            0 => "WARN",
            6 => "ERROR",
            _ => "OK",
        };
        insert(
            s,
            i,
            false,
            format!(
                "#{i:08}  {level:<5}  sensor {:04}  load {:02}%\r\n",
                i % 2000,
                i % 95
            )
            .into_bytes(),
        );
    }
    let t = s.model.tab_mut();
    t.status = Status::Open;
    t.counter.rx_rate = 92160;
}
fn inspector(s: &mut Workbench) {
    dashboard(s);
    let t = s.model.tab_mut();
    t.cfg.view_mode = 'S';
    t.selected = t.packets.back().cloned();
    s.model.layout.right_panel = Some("inspector".into());
}
fn sessions(s: &mut Workbench) {
    dashboard(s);
    s.dispatch(Action::New);
    fast(s);
    s.dispatch(Action::New);
    s.dispatch(Action::Choose("SIM:AT".into()));
    s.dispatch(Action::Switch(0));
    s.model.layout.plotter_open = true;
}
fn reply(s: &mut Workbench) {
    s.dispatch(Action::Choose("SIM:AT".into()));
    s.model.layout.left_panel = Some("autoreply".into());
    s.model.layout.plotter_open = false;
    for n in 0..20 {
        let tx = n % 2 == 1;
        insert(s, n, tx, if tx { b"OK\r\n" } else { b"AT\r\n" }.to_vec());
    }
    let t = s.model.tab_mut();
    t.auto_reply = true;
    t.status = Status::Open;
    t.hits.insert("ar-at-ok".into(), 10);
}
fn offline(s: &mut Workbench) {
    dashboard(s);
    s.dispatch(Action::Plug);
    let t = s.model.tab_mut();
    t.status = Status::Waiting;
    t.error = "模拟设备已拔出".into();
}
