use super::*;
use serialidea_core::codec::{LIMIT, Log};

#[test]
fn streamed_files_match_legacy_log_bytes_in_every_view() {
    let mut log = Log::default();
    log.push("12:00:00.123".into(), true, b"AT\r\n".to_vec());
    log.push(
        "12:00:00.124".into(),
        false,
        vec![0xce, 0xc2, 0xb6, 0xc8, 13, 10, 0],
    );
    log.push("12:00:00.125".into(), true, vec![0xfe]);
    log.push("12:00:01.123".into(), false, vec![0xff, 0x11]);
    for mode in ['T', 'H', 'D', 'S'] {
        for encoding in [TextEncoding::Utf8, TextEncoding::Gb18030] {
            for time in [false, true] {
                for (task, expected) in [
                    (
                        FileTask::Text,
                        log.snapshot_with_encoding(mode, time, encoding)
                            .into_bytes(),
                    ),
                    (
                        FileTask::RxText,
                        log.received_snapshot_with_encoding(mode, time, encoding)
                            .into_bytes(),
                    ),
                    (FileTask::Binary, log.received_bytes()),
                ] {
                    let mut out = Vec::new();
                    let format = LogFormat {
                        mode,
                        time,
                        encoding,
                        raw: false,
                    };
                    write_log(&mut out, &log, task, format).unwrap();
                    assert_eq!(out, expected);
                    if mode != 'T' {
                        out.clear();
                        write_log(
                            &mut out,
                            &log,
                            task,
                            LogFormat {
                                raw: true,
                                ..format
                            },
                        )
                        .unwrap();
                        assert_eq!(out, expected);
                    }
                }
            }
        }
    }
    let mut text = Vec::new();
    write_log(
        &mut text,
        &log,
        FileTask::RxText,
        LogFormat {
            mode: 'T',
            time: true,
            encoding: TextEncoding::Gb18030,
            raw: false,
        },
    )
    .unwrap();
    assert!(text.starts_with("12:00:00.124  RX  温度\\r\\n\\0\n".as_bytes()));
}

#[test]
fn raw_exports_complete_split_characters_in_their_own_direction() {
    for (encoding, rx, tx) in [
        (TextEncoding::Gb18030, &[0xce, 0xc2][..], &[0xb6, 0xc8][..]),
        (TextEncoding::Utf8, "温".as_bytes(), "度".as_bytes()),
    ] {
        let mut log = Log::default();
        log.push("a".into(), false, rx[..1].to_vec());
        log.push("b".into(), true, tx[..1].to_vec());
        log.push("c".into(), false, [&rx[1..], b"\r\n"].concat());
        log.push("d".into(), true, [&tx[1..], b"\0"].concat());
        let format = LogFormat {
            mode: 'T',
            time: true,
            encoding,
            raw: true,
        };
        let expected = [rx, b"\r\n"].concat();
        for (task, bytes) in [
            (
                FileTask::Text,
                "a  RX  \nb  TX  \nc  RX  温\\r\\n\nd  TX  度\\0\n".as_bytes(),
            ),
            (FileTask::RxText, "a  RX  \nc  RX  温\\r\\n\n".as_bytes()),
            (FileTask::Binary, expected.as_slice()),
        ] {
            let mut out = Vec::new();
            write_log(&mut out, &log, task, format).unwrap();
            assert_eq!(out, bytes);
        }
        assert_eq!(log.rows[0].bytes, &rx[..1]);
        assert_eq!(log.rows[1].bytes, &tx[..1]);
        assert_eq!(log.received_bytes(), expected);
        assert!(
            !log.snapshot_with_encoding('T', true, encoding)
                .contains('温')
        );
    }
}

#[test]
fn raw_text_is_not_truncated_to_the_analysis_window() {
    let mut log = Log::default();
    let text = "信号\r\n".repeat(32_768);
    log.push("a".into(), false, text.as_bytes()[..1].to_vec());
    log.push("b".into(), false, text.as_bytes()[1..].to_vec());
    let format = LogFormat {
        mode: 'T',
        raw: true,
        ..Default::default()
    };
    let mut out = Vec::new();
    write_log(&mut out, &log, FileTask::RxText, format).unwrap();
    assert_eq!(
        out,
        format!("RX  \nRX  {}\n", "信号\\r\\n".repeat(32_768)).as_bytes()
    );
}

#[test]
fn export_writes_all_retained_frames_and_replaces_only_on_success() {
    let mut log = Log::default();
    for i in 0..=LIMIT {
        log.push(i.to_string(), false, vec![i as u8; 19]);
    }
    assert_eq!(log.expired, 1);
    let dir = std::env::temp_dir().join(format!("serialidea-export-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("接收.bin");
    fs::write(&path, b"previous").unwrap();
    let result = export(&path, |out| {
        out.write_all(&vec![0; 100_000])?;
        Err(io::Error::other("模拟写入失败"))
    });
    assert!(result.unwrap_err().contains("模拟写入失败"));
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let size = export(&path, |out| {
        write_log(out, &log, FileTask::Binary, LogFormat::default())
    })
    .unwrap();
    assert_eq!(size as usize, LIMIT * 19);
    assert_eq!(fs::read(&path).unwrap(), log.received_bytes());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
