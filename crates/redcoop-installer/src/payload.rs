use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::{self, Read};

#[allow(dead_code)]
mod meta {
    include!(concat!(env!("OUT_DIR"), "/payload_meta.rs"));
}
pub use meta::*;

const ASI_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/redcoop_asi.gz"));
const SERVER_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/redcoop_server.gz"));

pub fn decompress_asi() -> io::Result<Vec<u8>> {
    decompress(ASI_GZ)
}

pub fn decompress_server() -> io::Result<Vec<u8>> {
    decompress(SERVER_GZ)
}

fn decompress(gz: &[u8]) -> io::Result<Vec<u8>> {
    let mut dec = GzDecoder::new(gz);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}
