#[cfg(all(test, target_os = "macos"))]
mod preview_plane_tests {
    use super::*;
    use ::hwcodec::ffmpeg::AVHWDeviceType::{self, *};

    fn compare(device: AVHWDeviceType, native: bool) {
        for (name, packet) in [
            ("h264", include_bytes!("../../../vendor/hwcodec/src/res/720p.h264").as_slice()),
            ("hevc", include_bytes!("../../../vendor/hwcodec/src/res/720p.h265").as_slice()),
        ] {
            let create = || HwRamDecoder {
                decoder: Decoder::new(DecodeContext {
                    name: name.into(), device_type: device, thread_count: 1,
                }).unwrap(),
                info: CodecInfo::default(),
            };
            let mut probe = create();
            let mut count = 0;
            for _ in 0..8 {
                let direct = probe.decoder.decode_borrowed(packet, |f| {
                    assert!(f.width > 0 && f.height > 0);
                    count += 1;
                }).unwrap();
                if count > 0 { assert_eq!(direct, native); break; }
            }
            assert!(count > 0, "{} produced no pictures", name);
            drop(probe);
            for fmt in [ImageFormat::ARGB, ImageFormat::ABGR] {
                let (mut legacy, mut stream) = (create(), create());
                let mut reference = ImageRgb::new(fmt, 64);
                let mut output = ImageRgb::new(fmt, 64);
                let mut scratch = Vec::new();
                let mut matched = 0;
                for _ in 0..8 {
                    let mut visible = false;
                    for frame in legacy.decode(packet).unwrap() {
                        frame.to_fmt(&mut reference, &mut scratch).unwrap();
                        visible = true;
                    }
                    assert_eq!(visible, stream.decode_into_rgb(packet, &mut output).unwrap());
                    if visible {
                        assert_eq!((reference.w, reference.h), (output.w, output.h));
                        assert_eq!(reference.raw.len(), output.raw.len());
                        assert!(reference.raw == output.raw, "{} {:?} pixels differ", name, fmt);
                        matched += 1;
                    }
                }
                assert!(matched > 0);
            }
        }
    }

    #[test]
    fn preview_software_planes_match_the_reference() { compare(AV_HWDEVICE_TYPE_NONE, false); }

    #[test]
    #[ignore = "requires VideoToolbox H.264 and HEVC hardware decoders"]
    fn preview_vt_planes_match_the_reference() { compare(AV_HWDEVICE_TYPE_VIDEOTOOLBOX, true); }

    #[test]
    #[ignore = "requires VideoToolbox H.264 and HEVC hardware decoders"]
    fn native_surface_output_owns_frames_and_falls_back_for_software() {
        use std::ffi::c_void;
        type Buffer = *mut c_void;
        extern "C" {
            fn dk_vt_begin_output();
            fn dk_vt_end_output() -> Buffer;
            fn CVPixelBufferGetIOSurface(image: Buffer) -> Buffer;
            fn CVPixelBufferGetWidth(image: Buffer) -> usize;
            fn CVPixelBufferGetHeight(image: Buffer) -> usize;
            fn CVPixelBufferGetPlaneCount(image: Buffer) -> usize;
            fn CVPixelBufferRelease(image: Buffer);
        }
        struct Owned(Buffer);
        impl Drop for Owned {
            fn drop(&mut self) { unsafe { CVPixelBufferRelease(self.0); } }
        }
        for (codec, packet) in [
            ("h264", include_bytes!("../../../vendor/hwcodec/src/res/720p.h264").as_slice()),
            ("hevc", include_bytes!("../../../vendor/hwcodec/src/res/720p.h265").as_slice()),
        ] {
            for hardware in [false, true] {
                let mut decoder = HwRamDecoder {
                    decoder: Decoder::new(DecodeContext {
                        name: codec.into(), device_type: if hardware { AV_HWDEVICE_TYPE_VIDEOTOOLBOX } else { AV_HWDEVICE_TYPE_NONE },
                        thread_count: 1,
                    }).unwrap(),
                    info: CodecInfo::default(),
                };
                let mut held = Vec::new();
                let mut cpu = 0;
                for _ in 0..8 {
                    unsafe { dk_vt_begin_output(); }
                    let decoded = decoder.decode(packet);
                    let handle = unsafe { dk_vt_end_output() };
                    if !handle.is_null() { held.push(Owned(handle)); }
                    cpu += decoded.unwrap().len();
                }
                assert_eq!(cpu > 0, !hardware, "unexpected CPU output for {codec}");
                if hardware { assert!(held.len() >= 2); } else { assert!(held.is_empty()); }
                // Returning to ordinary decode restores CPU delivery within the same decoder.
                assert!((0..8).any(|_| !decoder.decode(packet).unwrap().is_empty()));
                drop(decoder);
                for image in held {
                    unsafe {
                        assert!(!CVPixelBufferGetIOSurface(image.0).is_null());
                        assert_eq!((CVPixelBufferGetWidth(image.0), CVPixelBufferGetHeight(image.0)), (1280, 720));
                        assert_eq!(CVPixelBufferGetPlaneCount(image.0), 2);
                    }
                }
            }
        }
    }

    // Replay the same local HEVC stream in both orders. No window, transport,
    // desktop capture or screen recording permission participates in this measurement.
    #[test]
    #[ignore = "4K VideoToolbox decode benchmark"]
    fn benchmark_local_4k_hevc() {
        let mut encoder = Encoder::new(EncodeContext {
            name: "hevc_videotoolbox".into(), mc_name: None, width: 3840, height: 2160,
            pixfmt: DEFAULT_PIXFMT, align: HW_STRIDE_ALIGN as i32, fps: 60, gop: 30,
            rc: RC_CBR, quality: DEFAULT_HW_QUALITY, kbs: 20000, q: -1, thread_count: 1,
        }).unwrap();
        let mut yuv = vec![128; encoder.length as usize];
        let stride = encoder.linesize[0] as usize;
        let mut packets = Vec::new();
        for n in 0..160 {
            let row = n * 19 % 2100;
            for line in row..row + 30 {
                yuv[line * stride..line * stride + 3840].fill(30 + n as u8);
            }
            match encoder.encode(&yuv, (n * 1000 / 60) as i64) {
                Ok(frames) => packets.extend(frames.iter().map(|frame| frame.data.clone())),
                // This encoder reports -1 when no packet is available yet.
                Err(-1) => {}
                Err(code) => panic!("HEVC fixture encoder failed at frame {} ({})", n, code),
            }
            if packets.len() >= 100 { break; }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        drop(encoder);
        assert!(packets.len() >= 100, "incomplete local 4K stream");
        let mut reference = None;
        for borrowed in [false, true, true, false] {
            let mut decoder = HwRamDecoder {
                decoder: Decoder::new(DecodeContext {
                    name: "hevc".into(), device_type: AV_HWDEVICE_TYPE_VIDEOTOOLBOX, thread_count: 1,
                }).unwrap(),
                info: CodecInfo::default(),
            };
            let mut image = ImageRgb::new(ImageFormat::ARGB, 64);
            let mut scratch = Vec::new();
            let mut durations = Vec::new();
            let mut signatures = Vec::new();
            for (index, packet) in packets.iter().enumerate() {
                let start = std::time::Instant::now();
                let visible = if borrowed {
                    decoder.decode_into_rgb(packet, &mut image).unwrap()
                } else {
                    let frames = decoder.decode(packet).unwrap();
                    let mut any = false;
                    for frame in frames {
                        frame.to_fmt(&mut image, &mut scratch).unwrap();
                        any = true;
                    }
                    any
                };
                let elapsed = start.elapsed().as_micros();
                if visible {
                    assert_eq!((image.w, image.h), (3840, 2160));
                    signatures.push(image.raw.iter().step_by(65537).copied().collect::<Vec<_>>());
                    if index >= 10 { durations.push(elapsed); }
                }
            }
            assert!(durations.len() >= 80);
            assert!(signatures.windows(2).any(|frames| frames[0] != frames[1]));
            if let Some(expected) = &reference { assert_eq!(&signatures, expected); }
            else { reference = Some(signatures); }
            durations.sort_unstable();
            println!("4K HEVC {}: {} frames, median {} us, p95 {} us",
                if borrowed { "borrowed" } else { "legacy" }, durations.len(),
                durations[durations.len() / 2], durations[(durations.len() * 95 + 99) / 100 - 1]);
        }
    }
}
