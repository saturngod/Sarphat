//! Download Nara's LICENSE/NOTICE into a temp SARPHAT_HOME, interrupt-resume
//! one file, and check the sums: `cargo run --example download_check`.
use std::sync::atomic::AtomicBool;

use sarphat_core::models::{download, NARA};

fn main() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("SARPHAT_HOME", home.path());
    let bf = NARA.backend("onnx").unwrap();
    // Fake a partial LICENSE: first 1000 bytes of garbage-free prefix is unknown, so
    // write the real prefix by downloading once, truncating, and resuming.
    let cancel = AtomicBool::new(false);
    let root = download::download_with(&NARA, "onnx", Some(&[]), &mut |_| {}, &cancel, true, 3).unwrap();
    let lic = download::local_path("nara-mini-v1", "onnx", &bf.common[0]);
    let data = std::fs::read(&lic).unwrap();
    std::fs::remove_file(&lic).unwrap();
    std::fs::write(lic.with_file_name("LICENSE.part"), &data[..1000]).unwrap();
    let mut last = None;
    download::download_with(&NARA, "onnx", Some(&[]), &mut |p| last = Some(p.clone()), &cancel, true, 3).unwrap();
    assert_eq!(std::fs::read(&lic).unwrap(), data);
    println!("root {root:?}, last progress {last:?}");
    println!("installed: {}", download::is_installed(&NARA, "onnx", Some(&[])));
    println!("usage: {}", download::disk_usage(None));
}
