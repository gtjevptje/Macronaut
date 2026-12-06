// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;

use macronaut_engine::fakes::FakeClock;

use super::*;
use crate::platform::FakeOs;

/// A driver that records strokes and reports a fixed set of devices.
#[derive(Default)]
struct FakeDriver {
    devices: Vec<(u8, String)>,
    keys: Vec<(u8, KeyStroke)>,
    mice: Vec<(u8, MouseStroke)>,
}

impl Driver for FakeDriver {
    fn attached(&mut self, class: DeviceClass) -> Vec<(u8, String)> {
        self.devices
            .iter()
            .filter(|(s, _)| class.slots().contains(s))
            .cloned()
            .collect()
    }
    fn send_key(&mut self, slot: u8, stroke: KeyStroke) -> Result<(), InterceptionError> {
        self.keys.push((slot, stroke));
        Ok(())
    }
    fn send_mouse(&mut self, slot: u8, stroke: MouseStroke) -> Result<(), InterceptionError> {
        self.mice.push((slot, stroke));
        Ok(())
    }
}

fn temp_file(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("macronaut-win-test-{}-{tag}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir.join("interception.json")
}

type Backend = InterceptionBackend<FakeDriver, FakeOs, FakeClock>;

fn backend(file: &Path, devices: &[(u8, &str)]) -> Backend {
    let driver = FakeDriver {
        devices: devices
            .iter()
            .map(|(s, h)| (*s, (*h).to_string()))
            .collect(),
        ..FakeDriver::default()
    };
    InterceptionBackend::new(Some(driver), FakeOs::us_layout(), FakeClock::new(), file)
}

#[test]
fn the_device_file_merges_and_tolerates_garbage() {
    let f = temp_file("merge");
    let _ = std::fs::remove_file(&f);
    assert_eq!(load_saved(&f, DeviceClass::Keyboard), None);
    save_slot(&f, DeviceClass::Keyboard, 2, Some("KB\0ID\0\0")).unwrap();
    save_slot(&f, DeviceClass::Mouse, 11, Some("MOUSE")).unwrap();
    assert_eq!(
        load_saved(&f, DeviceClass::Keyboard),
        Some(Saved {
            slot: 2,
            hwid: Some("KB\0ID\0\0".into())
        })
    );
    assert_eq!(load_saved(&f, DeviceClass::Mouse).map(|s| s.slot), Some(11));
    std::fs::write(&f, "{not json").unwrap();
    assert_eq!(load_saved(&f, DeviceClass::Keyboard), None);
    // A slot outside its class's range is ignored.
    std::fs::write(&f, r#"{"keyboard_device": 12, "mouse_device": 3}"#).unwrap();
    assert_eq!(load_saved(&f, DeviceClass::Keyboard), None);
    assert_eq!(load_saved(&f, DeviceClass::Mouse), None);
    // A file with a slot and no ID still loads.
    std::fs::write(&f, r#"{"keyboard_device": 4}"#).unwrap();
    assert_eq!(
        load_saved(&f, DeviceClass::Keyboard),
        Some(Saved {
            slot: 4,
            hwid: None
        })
    );
}

#[test]
fn a_2x_device_file_reads_as_saved() {
    let f = temp_file("legacy");
    std::fs::write(
        &f,
        "{\n  \"keyboard_device\": 2,\n  \"hwid\": \"HID\\\\VID_1B1C&PID_1B3D\\u0000HID_DEVICE\\u0000\\u0000\"\n}",
    )
    .unwrap();
    assert_eq!(
        load_saved(&f, DeviceClass::Keyboard),
        Some(Saved {
            slot: 2,
            hwid: Some("HID\\VID_1B1C&PID_1B3D\0HID_DEVICE\0\0".into())
        })
    );
}

#[test]
fn resolution_rematches_by_hardware_id() {
    let kb = DeviceClass::Keyboard;
    let attached = vec![(0, "VIRTUAL".to_string()), (3, "REAL".to_string())];
    let saved = Saved {
        slot: 1,
        hwid: Some("REAL".into()),
    };
    assert_eq!(
        resolve(kb, Some(&saved), &attached),
        Ok(Resolved {
            slot: 3,
            moved: true,
            guessed: false
        })
    );
    let gone = Saved {
        slot: 1,
        hwid: Some("UNPLUGGED".into()),
    };
    assert_eq!(
        resolve(kb, Some(&gone), &attached),
        Err(InterceptionError::NotAttached {
            noun: "keyboard",
            flag: "--identify"
        })
    );
    let no_id = Saved {
        slot: 5,
        hwid: None,
    };
    assert_eq!(resolve(kb, Some(&no_id), &attached).map(|r| r.slot), Ok(5));
    let guess = resolve(kb, None, &attached);
    assert_eq!(guess.as_ref().map(|r| (r.slot, r.guessed)), Ok((0, true)));
    assert_eq!(
        resolve(DeviceClass::Mouse, None, &attached),
        Err(InterceptionError::NoDevice("mouse"))
    );
}

#[test]
fn a_moved_device_is_written_back() {
    let f = temp_file("moved");
    save_slot(&f, DeviceClass::Keyboard, 1, Some("REAL")).unwrap();
    save_slot(&f, DeviceClass::Mouse, 12, Some("M")).unwrap();
    let mut b = backend(&f, &[(4, "REAL"), (12, "M")]);
    assert_eq!(b.slot(DeviceClass::Keyboard), Ok(4));
    assert_eq!(
        load_saved(&f, DeviceClass::Keyboard).map(|s| s.slot),
        Some(4)
    );
    // The mouse entry survives the rewrite.
    assert_eq!(load_saved(&f, DeviceClass::Mouse).map(|s| s.slot), Some(12));
}

#[test]
fn keys_go_through_the_driver_by_position() {
    let f = temp_file("keys");
    save_slot(&f, DeviceClass::Keyboard, 2, Some("KB")).unwrap();
    let mut b = backend(&f, &[(2, "KB")]);
    b.key_down("w").unwrap();
    b.key_up("w").unwrap();
    b.key_down("right").unwrap();
    b.key_down("media_mute").unwrap();
    let keys = &b.driver().map(|d| d.keys.clone()).unwrap_or_default();
    assert_eq!(
        keys,
        &vec![
            (
                2,
                KeyStroke {
                    code: 0x11,
                    state: 0,
                    information: 0
                }
            ),
            (
                2,
                KeyStroke {
                    code: 0x11,
                    state: 1,
                    information: 0
                }
            ),
            (
                2,
                KeyStroke {
                    code: 0x4D,
                    state: 2,
                    information: 0
                }
            ),
            (
                2,
                KeyStroke {
                    code: 0x20,
                    state: 2,
                    information: 0
                }
            ),
        ]
    );
    // Pause has no single scancode: it goes the OS way.
    b.key_down("pause").unwrap();
    assert_eq!(b.os().calls.len(), 1);
    assert_eq!(
        b.key_down("bogus"),
        Err(InputError::UnknownKey("bogus".into()))
    );
}

#[test]
fn buttons_wheel_and_moves() {
    let f = temp_file("mouse");
    let _ = std::fs::remove_file(&f);
    let mut b = backend(&f, &[(0, "KB"), (10, "VIRTUAL"), (13, "REAL")]);
    b.button_down(Button::X2).unwrap();
    b.button_up(Button::X2).unwrap();
    b.wheel(0, -1).unwrap();
    b.move_to(1919, 0).unwrap();
    let mice = b.driver().map(|d| d.mice.clone()).unwrap_or_default();
    // Nothing identified: the first mouse slot is used.
    assert!(mice.iter().all(|(s, _)| *s == 10));
    assert_eq!(mice[0].1.state, 0x100);
    assert_eq!(mice[1].1.state, 0x200);
    assert_eq!((mice[0].1.x, mice[0].1.y, mice[0].1.flags), (0, 0, 0));
    assert_eq!((mice[2].1.state, mice[2].1.rolling), (0x400, -120));
    assert_eq!((mice[3].1.x, mice[3].1.flags), (65535, 3));
    assert_eq!(b.position(), Some((0, 0)));
}

#[test]
fn a_missing_driver_fails_every_call_with_the_reason() {
    let f = temp_file("missing");
    let mut b: Backend = InterceptionBackend::new(None, FakeOs::us_layout(), FakeClock::new(), &f);
    let e = b.key_down("a").unwrap_err();
    assert!(
        matches!(e, InputError::Failed(ref m) if m.contains("REBOOT")),
        "{e:?}"
    );
    assert!(b.button_down(Button::Left).is_err());
    assert!(b.os().calls.is_empty());
}

#[test]
fn typing_presses_keys_and_sends_unreachable_characters_as_text() {
    let f = temp_file("typing");
    save_slot(&f, DeviceClass::Keyboard, 1, None).unwrap();
    let mut b = backend(&f, &[(1, "KB")]);
    let opts = TypeOpts {
        cps: None,
        send_as: SendAs::Auto,
        key_positions: KeyPositions::Us,
        shift_for_capitals: false,
    };
    b.type_text("Hé", &opts, &|| true).unwrap();
    let keys = b.driver().map(|d| d.keys.clone()).unwrap_or_default();
    // Shift down, h down, h up, Shift up (released before the é).
    let codes: Vec<(u16, u16)> = keys.iter().map(|(_, k)| (k.code, k.state)).collect();
    assert_eq!(codes, vec![(0x2A, 0), (0x23, 0), (0x23, 1), (0x2A, 1)]);
    // The é went as two character records through the OS.
    assert_eq!(b.os().calls.len(), 2);
    assert_eq!(b.default_send_as(), SendAs::Keys);
}
