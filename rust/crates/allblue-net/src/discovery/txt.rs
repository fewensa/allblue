pub(super) fn parse(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut rest = bytes;
    let mut pairs = Vec::new();
    while let Some((&len, tail)) = rest.split_first() {
        let part = tail.get(..usize::from(len))?;
        let sep = part.iter().position(|b| *b == b'=').unwrap_or(part.len());
        if sep > 0 {
            pairs.push((
                std::str::from_utf8(&part[..sep]).ok()?.to_owned(),
                part.get(sep + 1..).unwrap_or_default().to_vec(),
            ))
        }
        rest = &tail[usize::from(len)..];
    }
    Some(pairs)
}
