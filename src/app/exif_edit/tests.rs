use super::*;

fn field_named(label: &str) -> &'static Field {
    FIELDS.iter().find(|field| field.label == label).unwrap()
}

fn encoded(format: image::ImageFormat) -> Vec<u8> {
    let image = image::RgbImage::from_fn(8, 6, |x, y| image::Rgb([x as u8 * 30, y as u8 * 40, 7]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn sample_values() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Description", "A long description of the picture"),
        ("Artist", "Zoë Ångström"),
        ("User comment", "héllo"),
        ("Date taken", "2024-03-09 18:45:07"),
        ("Exposure time (s)", "1/250"),
        ("Aperture (f-number)", "2.8"),
        ("ISO", "400"),
        ("Location", "-33.856800, 151.215300"),
    ]
}

#[test]
fn tags_round_trip_in_every_container_without_touching_pixels() {
    for format in [
        image::ImageFormat::Jpeg,
        image::ImageFormat::Png,
        image::ImageFormat::Tiff,
    ] {
        let original = encoded(format);
        let changes: Vec<_> = sample_values()
            .into_iter()
            .map(|(label, value)| (field_named(label), value))
            .collect();
        let updated = apply(&original, &changes).unwrap();
        let values = read_fields(&updated).unwrap();
        for (field, value) in FIELDS.iter().zip(&values) {
            let expected = sample_values()
                .iter()
                .find(|(label, _)| *label == field.label)
                .map_or("", |(_, value)| *value);
            assert_eq!(value, expected, "{format:?} {}", field.label);
        }
        assert_eq!(
            image::load_from_memory(&original).unwrap().to_rgb8(),
            image::load_from_memory(&updated).unwrap().to_rgb8(),
        );
        // An independent parser must accept the result.
        let exif = exif::Reader::new()
            .read_from_container(&mut std::io::Cursor::new(&updated))
            .unwrap();
        assert!(
            exif.get_field(exif::Tag::ISOSpeed, exif::In::PRIMARY)
                .is_none()
        );
        assert!(
            exif.get_field(exif::Tag::PhotographicSensitivity, exif::In::PRIMARY)
                .is_some()
        );
        assert!(
            exif.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
                .is_some()
        );
    }
}

#[test]
fn clearing_a_tag_removes_its_bytes_and_keeps_the_rest() {
    let original = encoded(image::ImageFormat::Jpeg);
    let filled = apply(
        &original,
        &[
            (field_named("Artist"), "Secret Person"),
            (field_named("Location"), "10.5, 20.25"),
            (field_named("Software"), "Kept"),
        ],
    )
    .unwrap();
    let cleared = apply(
        &filled,
        &[(field_named("Artist"), ""), (field_named("Location"), "")],
    )
    .unwrap();
    assert!(!cleared.windows(13).any(|window| window == b"Secret Person"));
    let values = read_fields(&cleared).unwrap();
    for (field, value) in FIELDS.iter().zip(values) {
        assert_eq!(
            value,
            if field.label == "Software" {
                "Kept"
            } else {
                ""
            }
        );
    }
}

#[test]
fn bad_input_is_rejected() {
    let original = encoded(image::ImageFormat::Jpeg);
    for (label, value) in [
        ("Date taken", "yesterday"),
        ("ISO", "70000"),
        ("Location", "100, 0"),
        ("Aperture (f-number)", "-1"),
    ] {
        assert!(apply(&original, &[(field_named(label), value)]).is_err());
    }
    assert!(apply(b"GIF89a", &[]).is_err());
    // Truncated or hostile offsets must not panic.
    let broken = b"II*\0\xFF\xFF\xFF\x7F".to_vec();
    assert!(read_fields(&broken).is_err());
}
