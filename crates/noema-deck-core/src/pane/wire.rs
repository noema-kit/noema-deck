//! What travels on a keeper's socket. A frame is a kind, a length of four
//! bytes and that many bytes.

use std::io::{self, Read, Write};

/// To the program, as typed.
pub const INPUT: u8 = b'i';
/// The terminal's rows, then its columns, two bytes each.
pub const RESIZE: u8 = b'r';
/// Stop the program, and with it the keeper.
pub const STOP: u8 = b's';
/// Keep the program running while Deck is away, with one byte: 1 to keep it
/// on, 0 to let it stop once done, as before.
pub const BACKGROUND: u8 = b'b';
/// The program's process number in four bytes, then the folder it started in.
pub const HELLO: u8 = b'h';
/// What the program printed.
pub const OUTPUT: u8 = b'o';
/// All that was kept has been sent, and what follows is new.
pub const LIVE: u8 = b'l';
/// Another Deck holds the keeper, which sends nothing more and lets go.
pub const BUSY: u8 = b'x';

/// The longest frame either side takes.
const LONGEST: usize = 16 << 20;
/// The most of a stream one frame carries.
const PART: usize = 1 << 20;

/// Writes `body` as a frame of `kind`. What is typed and what is printed are
/// streams, so a long stretch of either, such as a chat's line holding
/// pictures, goes as several frames that each fit.
pub fn write(to: &mut impl Write, kind: u8, body: &[u8]) -> io::Result<()> {
    if matches!(kind, INPUT | OUTPUT) && body.len() > PART {
        return body.chunks(PART).try_for_each(|part| write(to, kind, part));
    }
    let length = u32::try_from(body.len()).map_err(|_| io::Error::other("Frame too long"))?;
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.push(kind);
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(body);
    to.write_all(&frame)
}

pub fn read(from: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let [kind, length @ ..] = head;
    let length = u32::from_le_bytes(length) as usize;
    if length > LONGEST {
        return Err(io::Error::other("Frame too long"));
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body)?;
    Ok((kind, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_come_back_as_written() -> io::Result<()> {
        let mut line = Vec::new();
        write(&mut line, INPUT, b"hello")?;
        write(&mut line, LIVE, b"")?;
        let mut reader = line.as_slice();
        assert_eq!(read(&mut reader)?, (INPUT, b"hello".to_vec()));
        assert_eq!(read(&mut reader)?, (LIVE, Vec::new()));
        assert!(read(&mut reader).is_err());
        Ok(())
    }
}
