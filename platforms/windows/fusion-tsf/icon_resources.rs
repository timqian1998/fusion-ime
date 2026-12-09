const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const GROUP_ID: u16 = 1;

pub fn encode(ico: &[u8]) -> Result<Vec<u8>, &'static str> {
    let header = ico.get(..6).ok_or("missing ICO header")?;
    if header[..4] != [0, 0, 1, 0] {
        return Err("invalid ICO type");
    }
    let count = u16::from_le_bytes([header[4], header[5]]);
    if count == 0 {
        return Err("empty ICO directory");
    }
    let directory_end = 6 + usize::from(count) * 16;
    let directory = ico.get(6..directory_end).ok_or("truncated ICO directory")?;

    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]);
    let mut group = header.to_vec();
    for (id, image) in (1..=count).zip(directory.as_chunks::<16>().0) {
        let length = u32::from_le_bytes(image[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(image[12..16].try_into().unwrap()) as usize;
        let end = start.checked_add(length).ok_or("invalid ICO image size")?;
        if start < directory_end || length == 0 {
            return Err("invalid ICO image location");
        }
        let data = ico.get(start..end).ok_or("truncated ICO image")?;
        entry(&mut res, RT_ICON, id, 0x1030, data);
        // GRPICONDIRENTRY replaces the ICO file offset with a resource ID.
        group.extend_from_slice(&image[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, GROUP_ID, 0x1030, &group);
    Ok(res)
}

fn entry(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes()); // Header size for numeric IDs.
    for word in [0xffffu16, kind, 0xffff, id, 0, 0, flags, 0] {
        res.extend_from_slice(&word.to_le_bytes()); // Data version and language are zero.
    }
    res.extend_from_slice(&[0; 8]); // Version and characteristics.
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
