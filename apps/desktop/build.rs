// Resource 1 is also the icon GPUI loads for its Win32 window class.
// Write an MSVC .res directly so offline builds do not depend on rc.exe on PATH.
use std::{env, fs, path::PathBuf};

fn resource(out: &mut Vec<u8>, kind: u16, id: u16, bytes: &[u8]) {
    for n in [bytes.len() as u32, 32] {
        out.extend(n.to_le_bytes());
    }
    for n in [0xffff, kind, 0xffff, id] {
        out.extend(n.to_le_bytes());
    }
    out.extend([0; 16]);
    out.extend(bytes);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
fn main() {
    println!("cargo:rerun-if-changed=../../design/preview.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = fs::read("../../design/preview.ico").expect("DeskKite icon");
    assert_eq!(ico[..4], [0, 0, 1, 0]);
    let count = u16::from_le_bytes(ico[4..6].try_into().unwrap());
    assert!(count > 0);
    let mut res = vec![];
    resource(&mut res, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let start = 6 + i as usize * 16;
        let entry = &ico[start..start + 16];
        let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize;
        resource(&mut res, 3, i + 1, &ico[offset..offset + length]);
        group.extend(&entry[..12]);
        group.extend((i + 1).to_le_bytes());
    }
    resource(&mut res, 14, 1, &group);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("DeskKite.res");
    fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
