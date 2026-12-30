//! Offline scan loading, navigation, segmentation, and model inspection.
#![forbid(unsafe_code)]

pub mod arch;
pub mod demo;
pub mod dental;
pub mod export;
pub mod measure;
pub mod render;
pub mod scan;
pub mod segments;
pub mod session;
pub mod superres;
pub mod ui;
pub mod volume;

fn digest_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
pub mod meshing;
pub mod model;
