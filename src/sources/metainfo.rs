//! Validate the payload structure of a public .torrent before handing it to
//! a client or writing it to disk. The v1 hash alone identifies a dictionary,
//! but does not guarantee it describes a valid collection of files.
use bendy::decoding::{Decoder, Object};

fn segment(value: Object<'_, '_>) -> Option<()> {
    let bytes = value.try_into_bytes().ok()?;
    (!matches!(bytes, b"" | b"." | b"..") && !bytes.iter().any(|b| matches!(b, 0 | b'/' | b'\\')))
        .then_some(())
}
fn path(value: Object<'_, '_>) -> Option<()> {
    let mut list = value.try_into_list().ok()?;
    let mut present = false;
    while let Some(component) = list.next_object().ok()? {
        segment(component)?;
        present = true;
    }
    present.then_some(())
}
fn files(value: Object<'_, '_>) -> Option<u64> {
    let mut list = value.try_into_list().ok()?;
    let mut total = 0u64;
    while let Some(file) = list.next_object().ok()? {
        let mut record = file.try_into_dictionary().ok()?;
        let mut length = None;
        let mut have_path = false;
        while let Some((key, v)) = record.next_pair().ok()? {
            match key {
                b"length" => length = Some(v.try_into_integer().ok()?.parse::<u64>().ok()?),
                b"path" => {
                    path(v)?;
                    have_path = true;
                }
                b"path.utf-8" => path(v)?,
                _ => {}
            }
        }
        if !have_path {
            return None;
        }
        total = total.checked_add(length?)?;
    }
    Some(total)
}
fn valid_info(value: Object<'_, '_>) -> Option<()> {
    let mut info = value.try_into_dictionary().ok()?;
    let (mut size, mut piece_len, mut hashes) = (None, None, None);
    let mut named = false;
    while let Some((key, v)) = info.next_pair().ok()? {
        match key {
            b"name" => {
                segment(v)?;
                named = true;
            }
            b"name.utf-8" => segment(v)?,
            b"length" if size.is_none() => {
                size = Some(v.try_into_integer().ok()?.parse::<u64>().ok()?)
            }
            b"files" if size.is_none() => size = Some(files(v)?),
            b"length" | b"files" => return None,
            b"piece length" => piece_len = Some(v.try_into_integer().ok()?.parse::<u64>().ok()?),
            b"pieces" => hashes = Some(v.try_into_bytes().ok()?.len() as u64),
            _ => {}
        }
    }
    let block = piece_len?;
    let bytes = size?;
    (named && bytes > 0 && block > 0 && bytes.div_ceil(block).checked_mul(20)? == hashes?)
        .then_some(())
}
pub(super) fn valid(bytes: &[u8]) -> Option<()> {
    let mut decoder = Decoder::new(bytes).with_max_depth(64);
    let mut root = decoder.next_object().ok()??.try_into_dictionary().ok()?;
    while let Some((key, v)) = root.next_pair().ok()? {
        if key == b"info" {
            return valid_info(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enforces_file_layout_and_digest_count() {
        let info = |payload: &str| {
            format!(
                "d4:infod{payload}4:name1:x12:piece lengthi16e6:pieces20:01234567890123456789ee"
            )
        };
        assert!(valid(info("6:lengthi4e").as_bytes()).is_some());
        assert!(valid(info("5:filesld6:lengthi4e4:pathl3:abceee").as_bytes()).is_some());
        assert!(valid(info("5:filesld6:lengthi4e4:pathl2:..eee").as_bytes()).is_none());
        assert!(valid(info("6:lengthi17e").as_bytes()).is_none());
        assert!(valid(info("6:lengthi-1e").as_bytes()).is_none());
        assert!(valid(info("").as_bytes()).is_none());
    }
}
