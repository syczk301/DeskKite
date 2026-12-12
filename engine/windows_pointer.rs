fn to_absolute(v: i32, origin: i32, extent: i32) -> Option<i32> {
    if extent <= 0 {
        return None;
    }
    let width = i64::from(extent);
    let pixel = (i64::from(v) - i64::from(origin)).clamp(0, width - 1);
    if pixel == 0 {
        return Some(0);
    }
    if pixel == width - 1 {
        return Some(65535);
    }
    // Windows maps a normalized value n to pixel floor(n * width / 65536).
    // Use the middle of the integer interval for the requested physical pixel.
    let first_code = |p: i64| (p * 65536 + width - 1) / width;
    Some(((first_code(pixel) + first_code(pixel + 1) - 1) / 2) as i32)
}

#[cfg(test)]
mod preview_pointer_tests {
    use super::to_absolute;

    #[test]
    fn every_pixel_round_trips_on_single_and_spanning_desktops() {
        for (origin, width) in [(0, 1), (-5, 17), (0, 1920), (-2160, 2166),
                                (-3840, 7680), (1, 65535), (-65536, 65536)] {
            for offset in 0..width {
                let code = to_absolute(origin + offset, origin, width).unwrap();
                assert_eq!(i64::from(code) * i64::from(width) / 65536, i64::from(offset));
            }
        }
    }

    #[test]
    fn clips_out_of_bounds_and_rejects_missing_desktop() {
        assert_eq!(to_absolute(0, 0, 0), None);
        assert_eq!(to_absolute(4, 0, -1), None);
        assert_eq!(to_absolute(i32::MIN, i32::MAX, 7680), Some(0));
        assert_eq!(to_absolute(i32::MAX, i32::MIN, 7680), Some(65535));
        assert_eq!(to_absolute(0, 0, 1), Some(0));
    }
}
