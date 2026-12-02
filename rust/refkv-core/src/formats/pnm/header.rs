//! The header of a PNM file (formats/pnm/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#2-the-header>): the magic, then
//! the width, the height and the maxval, each after whitespace and comments, and the one whitespace
//! byte that ends it, which a comment may come before. A comment does not include its line end, which
//! is whitespace as any other.

/// The header's numbers, in its order.
pub const NUMBERS: [&str; 3] = ["width", "height", "maxval"];
/// The most bytes of a token a message shows.
const SHOWN: usize = 20;

/// Whitespace as the Netpbm documents give it, C's `isspace()`: space, TAB, LF, VT, FF and CR.
pub fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t'..=b'\r')
}

/// Whether `b` starts with the magic of a Netpbm image, of any of its formats, as a header begins:
/// `P`, a digit from 1 to 7, and whitespace or a comment's `#`.
pub fn is_magic(b: &[u8]) -> bool {
    matches!(b, [b'P', b'1'..=b'7', c, ..] if is_space(*c) || *c == b'#')
}

/// A number of the header: its value (saturated: no raster of it fits in a file), and its range.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Number {
    pub value: u64,
    pub range: (u64, u64),
}

/// A header, as its bytes give it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    /// the numbers of `NUMBERS`
    pub numbers: [Number; 3],
    /// each comment's text: the range of its bytes after the `#`, without its line end
    pub comments: Vec<(usize, usize)>,
    /// its length, the raster's offset
    pub length: u64,
}

/// What a file's first bytes hold of its header.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    Whole(Header),
    /// the bytes end before the header does
    Cut,
    /// why they are no header
    Problem(String),
}

/// Reads the header at the start of `b`, whose magic `is_magic` has taken. What it gives of bytes
/// that are not `Cut` it gives of any longer ones.
pub fn read(b: &[u8]) -> Read {
    let mut h = Header::default();
    let mut at = 2;
    for (k, name) in NUMBERS.iter().enumerate() {
        // the whitespace and comments before it
        loop {
            match b.get(at) {
                None => return Read::Cut,
                Some(&c) if is_space(c) => at += 1,
                Some(b'#') => match comment(b, at, &mut h) {
                    Some(end) => at = end,
                    None => return Read::Cut,
                },
                Some(_) => break,
            }
        }
        let start = at;
        let mut value = 0u64;
        loop {
            match b.get(at) {
                None => return Read::Cut,
                Some(&c) if c.is_ascii_digit() => {
                    value = value.saturating_mul(10).saturating_add(u64::from(c - b'0'));
                    at += 1;
                }
                Some(&c) if (is_space(c) || c == b'#') && at > start => break,
                Some(&c) => {
                    let token: String = b[start..at].iter().rev().take(SHOWN).rev().map(|&d| d as char).collect();
                    return Read::Problem(format!("the {name} is not a decimal number: the byte {c:02x} at {at} follows \"{token}\""));
                }
            }
        }
        h.numbers[k] = Number { value, range: (start as u64, (at - start) as u64) };
    }
    // the one whitespace byte after the maxval, or after a comment that touches it, ends the header
    if b.get(at) == Some(&b'#') {
        let Some(end) = comment(b, at, &mut h) else { return Read::Cut };
        at = end;
    }
    h.length = at as u64 + 1;
    Read::Whole(h)
}

/// Adds the comment whose `#` is at `at` in `b` to the header, and gives the offset of its line end;
/// None where `b` ends before it.
fn comment(b: &[u8], at: usize, h: &mut Header) -> Option<usize> {
    let n = b[at..].iter().position(|&c| matches!(c, b'\n' | b'\r'))?;
    h.comments.push((at + 1, n - 1));
    Some(at + n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole header's numbers, comments and length; every shorter prefix of it is cut, so that
    /// what is read does not depend on how the reads cut the file; and bytes after it change nothing.
    #[test]
    fn reads_a_header_whole_or_cut() {
        let cases: [(&[u8], [u64; 3], &[&[u8]]); 6] = [
            (b"P5\n4 3\n255\n", [4, 3, 255], &[]),
            (b"P6 4\t3\r\n065535 ", [4, 3, 65535], &[]),
            (b"P5\n# a\n#b\r\n4 #c # d\n3\x0b\x0c255\r", [4, 3, 255], &[b" a", b"b", b"c # d"]),
            (b"P5\n#\n4 3 255\n", [4, 3, 255], &[b""]),
            (b"P5#a\n4#b\n3#c\r255#d\n", [4, 3, 255], &[b"a", b"b", b"c", b"d"]),
            (b"P5 99999999999999999999999 1 1\n", [u64::MAX, 1, 1], &[]),
        ];
        for (b, numbers, comments) in cases {
            let shown = String::from_utf8_lossy(b);
            let longer = [b, b"\n# not the header's"].concat();
            for bytes in [b, &longer] {
                let Read::Whole(h) = read(bytes) else { panic!("{shown}: {:?}", read(bytes)) };
                assert_eq!(h.numbers.map(|n| n.value), numbers, "{shown}");
                let texts: Vec<&[u8]> = h.comments.iter().map(|&(o, n)| &b[o..o + n]).collect();
                assert_eq!(texts, comments, "{shown}");
                assert_eq!(h.length, b.len() as u64, "{shown}");
                let (o, n) = h.numbers[2].range;
                assert!(b[o as usize..(o + n) as usize].iter().all(u8::is_ascii_digit), "{shown}");
            }
            for n in 2..b.len() {
                assert_eq!(read(&b[..n]), Read::Cut, "{shown}, its first {n} bytes");
            }
        }
    }
}
