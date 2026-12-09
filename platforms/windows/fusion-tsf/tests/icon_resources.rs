#[path = "../icon_resources.rs"]
mod icon_resources;

const ICO: &[u8] = include_bytes!("../../../../assets/icon/fusion.ico");
const SIZES: [u16; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn u16_at(bytes: &[u8], start: usize) -> u16 {
    u16::from_le_bytes(bytes[start..start + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], start: usize) -> usize {
    u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize
}

fn check_icon_group(group: &[u8], get_image: impl Fn(u16) -> Vec<u8>) {
    assert_eq!(u16_at(group, 0), 0);
    assert_eq!(u16_at(group, 2), 1);
    assert_eq!(usize::from(u16_at(group, 4)), SIZES.len());
    assert_eq!(group.len(), 6 + 14 * SIZES.len());
    for (i, (image, size)) in group[6..].as_chunks::<14>().0.iter().zip(SIZES).enumerate() {
        assert_eq!(image[0], size as u8);
        assert_eq!(image[1], size as u8);
        assert_eq!(u16_at(image, 4), 1);
        assert_eq!(u16_at(image, 6), 32);
        let id = u16_at(image, 12);
        assert_eq!(usize::from(id), i + 1);
        let from = u32_at(ICO, 6 + 16 * i + 12);
        let length = u32_at(image, 8);
        assert_eq!(length, u32_at(ICO, 6 + 16 * i + 8));
        assert_eq!(get_image(id), ICO[from..from + length]);
    }
}

#[test]
fn res_round_trips_all_icon_sizes() {
    let res = icon_resources::encode(ICO).unwrap();
    let mut rest = res.as_slice();
    let mut entries = Vec::new();
    while !rest.is_empty() {
        let length = u32_at(rest, 0);
        let header = u32_at(rest, 4);
        assert_eq!(header, 32);
        assert_eq!(u16_at(rest, 8), 0xffff);
        assert_eq!(u16_at(rest, 12), 0xffff);
        let kind = u16_at(rest, 10);
        let id = u16_at(rest, 14);
        let end = header + length;
        entries.push((kind, id, &rest[header..end]));
        rest = &rest[end.next_multiple_of(4)..];
    }
    assert_eq!(entries[0], (0, 0, [].as_slice()));
    assert_eq!(entries.len(), 2 + SIZES.len());
    let (kind, id, group) = entries[SIZES.len() + 1];
    assert_eq!((kind, id), (14, 1));
    check_icon_group(group, |id| {
        let (kind, name, data) = entries[usize::from(id)];
        assert_eq!((kind, name), (3, id));
        data.to_vec()
    });
}

#[test]
fn res_rejects_a_truncated_icon() {
    assert!(icon_resources::encode(&ICO[..ICO.len() - 1]).is_err());
}
