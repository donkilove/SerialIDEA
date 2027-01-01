use super::*;
use std::fs;

#[test]
fn png_and_csv_export_capture_frozen_trace_and_reject_stale_dialogs() {
    let dir = std::env::temp_dir().join(format!(
        "serialidea-wave-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("波形.png");
    let csv = dir.join("波形.csv");
    fs::write(&file, b"keep this file").unwrap();
    let mut rt = app();
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, |t| t.trace.series.samples.len() >= 8);
    click(&mut rt, "pause-plot");
    let t = rt.state.model.tab();
    let id = t.id.clone();
    let generation = t.generation;
    let expected = t.trace.frozen.as_ref().unwrap().to_csv();
    let export = Action::PlotImage(id.clone(), generation, file.clone());
    dispatch(
        &mut rt,
        Action::PlotImage(id.clone(), generation + 1, file.clone()),
    );
    assert!(rt.state.model.note.contains("会话已改变"));
    assert_eq!(fs::read(&file).unwrap(), b"keep this file");
    dispatch(
        &mut rt,
        Action::File(
            serialidea_ui::FileTask::Csv,
            id.clone(),
            generation,
            csv.clone(),
        ),
    );
    wait_for(&mut rt, |_| {
        fs::read_to_string(&csv).is_ok_and(|s| s == expected)
    });
    dispatch(&mut rt, export.clone());
    dispatch(&mut rt, Action::ClearPlot);
    dispatch(&mut rt, Action::New);
    dispatch(&mut rt, export);
    assert!(rt.state.model.note.contains("会话已改变"));
    drop(rt); // must drain the outstanding encoder, even before the next frame
    let bytes = fs::read(&file).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(bytes.ends_with(b"IEND\xaeB\x60\x82"));
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 2048);
    assert_eq!(fs::read_to_string(&csv).unwrap(), expected);
    fs::remove_file(file).unwrap();
    fs::remove_file(csv).unwrap();
    fs::remove_dir(dir).unwrap();
}
