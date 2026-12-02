//! YCBT framing: `[group, key, len_lo, len_hi, payload…, crc_lo, crc_hi]`,
//! `len = payload + 6`, CRC16 over everything except the CRC itself.

/// The ring's CRC16 variant (CCITT, init 0xFFFF), as in `research/ble-probe/yc.py`.
pub fn crc16(data: &[u8]) -> u16 {
    let mut s: u16 = 0xFFFF;
    for &b in data {
        s = s.rotate_left(8) ^ b as u16;
        s ^= (s & 0xFF) >> 4;
        s ^= s << 12;
        s ^= (s & 0xFF) << 5;
    }
    s
}

/// Builds a frame. Only `Command::frame` should use this for frames sent to the ring;
/// it's public so tests and tools can rebuild ring → host frames from logged payloads.
pub fn encode(data_type: u16, payload: &[u8]) -> Vec<u8> {
    let len = (payload.len() + 6) as u16;
    let mut out = Vec::with_capacity(payload.len() + 6);
    out.extend_from_slice(&data_type.to_be_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    let crc = crc16(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub data_type: u16,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    TooShort,
    BadCrc,
}

impl Frame {
    /// Parses one notification. Trailing bytes beyond the declared length are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Frame, ParseError> {
        if bytes.len() < 6 {
            return Err(ParseError::TooShort);
        }
        let len = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
        if len < 6 || bytes.len() < len {
            return Err(ParseError::TooShort);
        }
        let crc = u16::from_le_bytes([bytes[len - 2], bytes[len - 1]]);
        if crc16(&bytes[..len - 2]) != crc {
            return Err(ParseError::BadCrc);
        }
        Ok(Frame {
            data_type: u16::from_be_bytes([bytes[0], bytes[1]]),
            payload: bytes[4..len - 2].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_python_reference() {
        // yc.py: frame(0x0200, b"GC"), frame(0x0580, b"\x00")
        assert_eq!(encode(0x0200, b"GC"), [0x02, 0x00, 0x08, 0x00, 0x47, 0x43, 0x6f, 0xec]);
        assert_eq!(encode(0x0580, &[0]), [0x05, 0x80, 0x07, 0x00, 0x00, 0xf3, 0x6a]);
        // Block trailer from the overnight log: crc16 over the sport data payload = 0x2424.
        let sport = [0x08, 0x31, 0x76, 0x32, 0x10, 0x38, 0x76, 0x32, 0x55, 0x00, 0x3a, 0x00, 0x05, 0x00];
        assert_eq!(crc16(&sport), 0x2424);
        let f = encode(0x0506, &[]);
        assert_eq!(Frame::parse(&f).unwrap(), Frame { data_type: 0x0506, payload: vec![] });
    }

    #[test]
    fn rejects_corruption() {
        let mut f = encode(0x0515, &[1, 2, 3, 4, 0, 60]);
        f[5] ^= 1;
        assert_eq!(Frame::parse(&f), Err(ParseError::BadCrc));
        assert_eq!(Frame::parse(&f[..5]), Err(ParseError::TooShort));
    }
}
