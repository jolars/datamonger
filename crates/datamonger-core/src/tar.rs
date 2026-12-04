use std::io::{self, BufRead, BufReader, Read, Take};

use crate::{Control, Error, ErrorKind, Result};

const BLOCK: usize = 512;

fn number(field: &[u8]) -> Option<u64> {
    if field[0] == 0x80 {
        return field[1..].iter().try_fold(0u64, |value, &byte| {
            value.checked_mul(256)?.checked_add(u64::from(byte))
        });
    }
    let digits = std::str::from_utf8(field).ok()?.trim_matches([' ', '\0']);
    u64::from_str_radix(digits, 8)
        .ok()
        .filter(|_| digits.bytes().all(|byte| matches!(byte, b'0'..=b'7')))
}

fn name(field: &[u8]) -> &[u8] {
    field.split(|&byte| byte == 0).next().unwrap_or_default()
}

struct Member<R>(Take<R>);

impl<R: Read> Read for Member<R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = self.0.read(output)?;
        if count == 0 && !output.is_empty() && self.0.limit() != 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated TAR member",
            ));
        }
        Ok(count)
    }
}

/// Select the first exact regular-file name from a decompressed TAR stream.
pub fn tar_member_reader<'a>(
    mut source: impl BufRead + 'a,
    member: &str,
    control: &mut (impl Control + ?Sized),
) -> Result<Box<dyn BufRead + 'a>> {
    let bad = |reason: &str| {
        Error::new(
            ErrorKind::Decode,
            format!("TAR member {member:?}: {reason}"),
        )
    };
    if member.is_empty() || member.contains('\0') {
        return Err(bad("invalid member name"));
    }
    loop {
        control.checkpoint()?;
        let mut header = [0; BLOCK];
        source
            .read_exact(&mut header)
            .map_err(|error| bad(&error.to_string()))?;
        if header.iter().all(|&byte| byte == 0) {
            return Err(bad("member not found"));
        }
        let checksum: u64 = header[..148]
            .iter()
            .chain(&header[156..])
            .map(|&byte| u64::from(byte))
            .sum::<u64>()
            + 8 * 32;
        if number(&header[148..156]) != Some(checksum) {
            return Err(bad("invalid header checksum"));
        }
        let size = number(&header[124..136]).ok_or_else(|| bad("invalid member size"))?;
        let kind = header[156];
        let regular = matches!(kind, 0 | b'0');
        if !regular && !matches!(kind, b'1'..=b'6') {
            return Err(bad("unsupported TAR entry type"));
        }
        let path = name(&header[..100]);
        let prefix = if &header[257..263] == b"ustar\0" {
            name(&header[345..500])
        } else {
            &[]
        };
        let requested = member.as_bytes();
        let matches = if prefix.is_empty() {
            requested == path
        } else {
            requested
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix(b"/"))
                == Some(path)
        };
        if matches {
            if !regular || path.ends_with(b"/") {
                return Err(bad("expected a regular file"));
            }
            return Ok(Box::new(BufReader::new(Member(source.take(size)))));
        }
        let padding = (512 - size % 512) % 512;
        let mut remaining = size
            .checked_add(padding)
            .ok_or_else(|| bad("member size overflow"))?;
        while remaining != 0 {
            control.checkpoint()?;
            let chunk = remaining.min(1024 * 1024);
            let count = io::copy(&mut source.by_ref().take(chunk), &mut io::sink())
                .map_err(|error| bad(&error.to_string()))?;
            if count != chunk {
                return Err(bad("truncated preceding TAR member"));
            }
            remaining -= count;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(archive: &mut Vec<u8>, path: &[u8], kind: u8, size: usize, payload: &[u8]) {
        let mut header = [0; BLOCK];
        header[..path.len()].copy_from_slice(path);
        header[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        header[148..156].fill(b' ');
        header[156] = kind;
        let checksum: u64 = header.iter().map(|&byte| u64::from(byte)).sum();
        header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
        archive.extend_from_slice(&header);
        archive.extend_from_slice(payload);
        archive.resize(archive.len().next_multiple_of(BLOCK), 0);
    }

    #[test]
    fn selects_first_exact_match_after_padding() {
        let mut archive = Vec::new();
        append(&mut archive, b"OTHER", b'0', 7, b"ignored");
        append(&mut archive, b"dir/data", b'0', 3, b"one");
        append(&mut archive, b"dir/data", b'0', 3, b"two");
        archive.extend_from_slice(&[0; BLOCK]);
        let mut output = Vec::new();
        tar_member_reader(&archive[..], "dir/data", &mut || Ok(()))
            .unwrap()
            .read_to_end(&mut output)
            .unwrap();
        assert_eq!(output, b"one");
        assert!(tar_member_reader(&archive[..], "dir/Data", &mut || Ok(())).is_err());
        let mut calls = 0;
        assert!(
            matches!(tar_member_reader(&archive[..], "dir/data", &mut || {
            calls += 1;
            if calls == 2 { Err(Error::new(ErrorKind::Interrupted, "stop")) } else { Ok(()) }
        }), Err(error) if error.kind == ErrorKind::Interrupted)
        );
    }

    #[test]
    fn rejects_invalid_headers_and_truncated_payload() {
        let mut archive = Vec::new();
        append(&mut archive, b"data", b'2', 0, b"");
        assert!(tar_member_reader(&archive[..], "data", &mut || Ok(())).is_err());
        archive.clear();
        append(&mut archive, b"data", b'0', 10, b"abc");
        archive.truncate(BLOCK + 3);
        assert!(tar_member_reader(&archive[..], "data", &mut || Ok(()))
            .unwrap()
            .read_to_end(&mut Vec::new())
            .is_err());
        archive[20] = 1;
        assert!(tar_member_reader(&archive[..], "data", &mut || Ok(())).is_err());
    }

    #[test]
    fn reads_large_gnu_size() {
        assert_eq!(
            number(&[0x80, 0, 0, 0, 0, 0, 2, 0x39, 0xae, 0x72, 0x32, 0x8c]),
            Some(2_446_763_111_052)
        );
        assert_eq!(number(&[0x80, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(number(&[0xff; 12]), None);
    }
}
