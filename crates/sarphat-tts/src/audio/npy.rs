//! Minimal `.npy` (NumPy v1.0) for 1-D float32 arrays, so the export segment
//! cache is shared with the Python app (`np.save` / `np.load`).

use std::{fs, io, path::Path};

pub fn encode(samples: &[f32]) -> Vec<u8> {
    let mut header = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({},), }}", samples.len());
    // magic(6) + version(2) + len(2) + header + '\n' is a multiple of 64.
    let total = 10 + header.len() + 1;
    header.push_str(&" ".repeat((64 - total % 64) % 64));
    header.push('\n');
    let mut out = Vec::with_capacity(10 + header.len() + samples.len() * 4);
    out.extend_from_slice(b"\x93NUMPY\x01\x00");
    out.extend_from_slice(&(header.len() as u16).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn decode(data: &[u8]) -> io::Result<Vec<f32>> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, format!("npy: {m}"));
    if data.len() < 10 || &data[..6] != b"\x93NUMPY" {
        return Err(bad("not a .npy file"));
    }
    let (hlen, start) = match data[6] {
        1 => (u16::from_le_bytes([data[8], data[9]]) as usize, 10),
        2 | 3 if data.len() >= 12 => (u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize, 12),
        _ => return Err(bad("unsupported version")),
    };
    let header = std::str::from_utf8(data.get(start..start + hlen).ok_or_else(|| bad("short header"))?)
        .map_err(|_| bad("header"))?;
    if !header.contains("'descr': '<f4'") || header.contains("'fortran_order': True") {
        return Err(bad("expected little-endian float32"));
    }
    let body = &data[start + hlen..];
    Ok(body.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
}

pub fn load(path: &Path) -> io::Result<Vec<f32>> {
    decode(&fs::read(path)?)
}

/// Write via a temp name and rename, so a crash never leaves a short file.
pub fn save(path: &Path, samples: &[f32]) -> io::Result<()> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let tmp = path.with_file_name(format!("{stem}.tmp.npy"));
    fs::write(&tmp, encode(samples))?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_numpy() {
        let b = super::encode(&[0.0, 1.0, 2.0]);
        assert_eq!(
            &b[..128],
            &b"\x93NUMPY\x01\x00v\x00{'descr': '<f4', 'fortran_order': False, 'shape': (3,), }                                                            \n"[..]
        );
        assert_eq!(super::decode(&b).unwrap(), [0.0, 1.0, 2.0]);
    }
}
