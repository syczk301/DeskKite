"""Apply the Windows Preview HEVC high-FPS preset to the RAM-input NVENC path."""
def install(patch):
    qos = 'server/video_qos.rs'
    old = '''        let cap = self.users.values()
            .map(|viewer| viewer.custom_fps.unwrap_or(FPS))
            .min()
            .unwrap_or(FPS);'''
    patch(qos, old.encode(), b'        let cap = self.requested_capture_fps();')
    anchor = '    #[inline]\n    #[cfg(all(windows, feature = "vram"))]\n    pub(super) fn vram_encoder_fps'
    helpers = '''    #[cfg(all(windows, feature = "vram"))]
    fn requested_capture_fps(&self) -> u32 {
        self.users.values()
            .map(|viewer| viewer.custom_fps.unwrap_or(FPS))
            .min()
            .unwrap_or(FPS)
    }

    #[cfg(all(windows, feature = "vram"))]
    pub(super) fn fast_ram_encoder(&self, name: &str) -> bool {
        name == "hevc_nvenc" && self.requested_capture_fps() >= 100
    }

'''
    patch(qos, anchor.encode(), (helpers + anchor).encode())
    service = 'server/video_service.rs'
    anchor = 'HwRamEncoderConfig {\n                    name: hw.name,'
    patch(service, anchor.encode(), b'''HwRamEncoderConfig {
                    #[cfg(all(windows, feature = "vram"))]
                    fast_preset: VIDEO_QOS.lock().unwrap().fast_ram_encoder(&hw.name),
                    #[cfg(not(all(windows, feature = "vram")))]
                    fast_preset: false,
                    name: hw.name,''')
    anchor = '    *spf = video_qos.spf();\n    if *ratio'
    patch(service, anchor.encode(), ('''    #[cfg(all(windows, feature = "vram"))]
    if let EncoderCfg::HWRAM(cfg) = _cfg {
        if cfg.fast_preset != video_qos.fast_ram_encoder(&cfg.name) {
            log::info!("Restarting RAM-input HEVC encoder for frame-rate preset change");
            bail!("SWITCH");
        }
    }
''' + anchor).encode())
    hw = '../libs/scrap/src/common/hwcodec.rs'
    patch(hw, b'pub struct HwRamEncoderConfig {', b'pub struct HwRamEncoderConfig {\n    pub fast_preset: bool,')
    patch(hw, b'                    quality: DEFAULT_HW_QUALITY,', b'                    quality: if config.fast_preset { Quality_Low } else { DEFAULT_HW_QUALITY },')
    for path, name in [('server/video_service/static_refresh.rs', 'name.to_owned()'),
                       ('../libs/scrap/examples/benchmark.rs', 'info.name.clone()')]:
        anchor = 'HwRamEncoderConfig {\n                name: ' + name + ','
        patch(path, anchor.encode(), anchor.replace('                name:', '                fast_preset: false,\n                name:').encode())
    codec = '../libs/vendor/hwcodec/cpp/ffmpeg_ram/ffmpeg_ram_encode.cpp'
    patch(codec, b'    // util_encode::set_quality(c_->priv_data, name_, quality_);',
          b'''    if (name_ == "hevc_nvenc" && quality_ == Quality_Low &&
        !util_encode::set_quality(c_->priv_data, name_, quality_)) {
      LOG_WARN(std::string("NVENC fast preset unavailable, using the driver default"));
    }''')
    test = 'server/video_qos/tests/smoke.rs'
    anchor = '        assert_eq!(qos.vram_encoder_fps(0x1002), 30);'
    patch(test, anchor.encode(), (anchor + """
        assert_eq!(qos.fast_ram_encoder("hevc_nvenc"), cap >= 100);
        assert!(!qos.fast_ram_encoder("h264_nvenc"));
        assert!(!qos.fast_ram_encoder("hevc_qsv"));""").encode())
    anchor = '        assert_eq!(qos.vram_encoder_fps(0x10de), 160);'
    patch(test, anchor.encode(), (anchor + '\n        assert!(qos.fast_ram_encoder("hevc_nvenc"));').encode())
    anchor = '    assert_eq!(qos.vram_encoder_fps(0x10de), 30);\n}'
    patch(test, anchor.encode(), ('    assert!(!qos.fast_ram_encoder("hevc_nvenc"));\n' + anchor).encode())
