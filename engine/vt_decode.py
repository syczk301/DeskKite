"""Use the VideoToolbox planes while FFmpeg still owns the frame."""
from pathlib import Path
from hashlib import sha256


def install_conversion(patch, name, source, payload):
    # Keep the generated Rust region updatable without stacking two impls.
    anchor = b"pub struct HwRamDecoderImage<'a>"
    tag = b"// DeskKite VideoToolbox overlay sha256 "
    updated = tag + sha256(payload).hexdigest().encode() + b"\n" + payload
    previous = b""
    if tag in source:
        start = source.index(tag)
        header, previous = source[start:source.index(anchor, start)].split(b"\n", 1)
        if source.count(tag) != 1 or header != tag + sha256(previous).hexdigest().encode():
            raise ValueError(f"Modified generated VideoToolbox region in {name}")
        previous = header + b"\n" + previous
    else:
        start = b'#[cfg(target_os = "macos")]\nimpl HwRamDecoder {\n    pub fn decode_into_rgb'
        if start in source:
            previous = source[source.index(start):source.index(anchor)]
            # The initial ZK development overlay predates the content stamp.
            if previous != payload and sha256(previous).hexdigest() != "c18d1c57a78c8c4b76c039baa69cd0eba098656ebf088fbd5c36cf419cc712f4":
                raise ValueError(f"Unrecognized existing VideoToolbox implementation in {name}")
    patch(name, previous + anchor, updated + anchor)


def install(patch, engine_src):
    snippets = Path(__file__).with_name('vt')
    vendor = '../libs/vendor/hwcodec/'
    cpp = vendor + 'cpp/ffmpeg_ram/ffmpeg_ram_decode.cpp'
    header = vendor + 'cpp/ffmpeg_ram/ffmpeg_ram_ffi.h'
    declaration = b'''#ifdef __APPLE__
int ffmpeg_ram_decode_borrowed(void *decoder, const uint8_t *data, int length,
                               const void *context, RamDecodeCallback callback);
#endif
'''
    patch(header, b'void ffmpeg_ram_free_encoder(', declaration + b'void ffmpeg_ram_free_encoder(')
    includes = b'''#if defined(__APPLE__)
#include <TargetConditionals.h>
#if TARGET_OS_OSX
#include <CoreVideo/CoreVideo.h>
#include <climits>
#endif
#endif
'''
    patch(cpp, b'#include <memory>', includes + b'#include <memory>')
    patch(cpp, b'class FFmpegRamDecoder {', (snippets/'surface.cpp').read_bytes() + b'\nclass FFmpegRamDecoder {')
    patch(cpp, b'  RamDecodeCallback callback_ = NULL;', b'''  RamDecodeCallback callback_ = NULL;
#if defined(__APPLE__) && TARGET_OS_OSX
  RamDecodeCallback borrowed_callback_ = nullptr;
  bool read_native_planes_ = false;
#endif''')
    key = b'''#if FF_API_FRAME_KEY
      int key_frame = frame_->flags & AV_FRAME_FLAG_KEY;
#else
      int key_frame = frame_->key_frame;
#endif'''
    patch(cpp, key + b'\n\n      callback_(obj,', b'''      auto output = callback_;
#if defined(__APPLE__) && TARGET_OS_OSX
      if (borrowed_callback_) output = borrowed_callback_;
#endif
      output(obj,''')
    anchor = b'      if (hwaccel_) {\n        if (!frame_->hw_frames_ctx)'
    patch(cpp, anchor, key + b'''
#if defined(__APPLE__) && TARGET_OS_OSX
      if (borrowed_callback_ && read_vt_nv12(frame_, borrowed_callback_, obj, key_frame)) {
        read_native_planes_ = true;
        decoded = true;
        continue;
      }
#endif
''' + anchor)
    end = b'  return HWCODEC_ERR_COMMON;\n}'
    patch(cpp, end, end + b'''

#if defined(__APPLE__) && TARGET_OS_OSX
extern "C" int ffmpeg_ram_decode_borrowed(FFmpegRamDecoder *decoder, const uint8_t *data,
                                         int length, const void *obj, RamDecodeCallback cb) {
  if (!decoder || !cb) return HWCODEC_ERR_COMMON;
  decoder->read_native_planes_ = false;
  decoder->borrowed_callback_ = cb;
  int rc = ffmpeg_ram_decode(decoder, data, length, obj);
  decoder->borrowed_callback_ = nullptr;
  return rc == HWCODEC_SUCCESS && decoder->read_native_planes_ ? 1 : rc;
}
#endif''')
    surface_start = (snippets/'surface.cpp').read_bytes()
    # A generated checkout may already have the earlier unstamped overlay.
    # Replace that exact region, never stack two copies or erase a local change.
    output = (snippets/'output.cpp').read_bytes()
    stamp = b'// DeskKite native video sha256 '
    source = (engine_src/cpp).read_bytes()
    before = source[:source.index(surface_start)]
    marker = b'#if defined(__APPLE__) && TARGET_OS_OSX\n// Only the Preview video worker'
    previous = b''
    if stamp in before:
        previous = before[before.index(stamp):]
        header, body = previous.split(b'\n', 1)
        if not body.endswith(b'\n') or header != stamp + sha256(body[:-1]).hexdigest().encode():
            raise ValueError("Modified generated native video overlay")
    elif marker in before:
        previous = before[before.index(marker):]
        if sha256(previous[:-1]).hexdigest() != 'dba97be2d3720559883501ef8b0b96e12559f6398ad8dc1cff54b7adab0e8eed':
            raise ValueError("Unrecognized native video overlay")
    current = stamp + sha256(output).hexdigest().encode() + b'\n' + output + b'\n'
    patch(cpp, previous + surface_start, current + surface_start)
    # FFmpeg calls this exactly once for every output frame, before any GPU-to-CPU transfer.
    receive = b'      if ((ret = avcodec_receive_frame(c_, frame_)) != 0) {'
    end_receive = b'        goto _exit;\n      }'
    block = (engine_src/cpp).read_bytes().split(receive, 1)[1].split(end_receive, 1)[0]
    receive += block + end_receive
    patch(cpp, receive, receive + b'\n#if defined(__APPLE__) && TARGET_OS_OSX\n      if (dk_offer_surface(frame_)) { decoded = true; continue; }\n#endif')

    handle = b'                let res = self.decoder.handle_video_frame('
    guard = b'                #[cfg(target_os = "macos")]\n                let native = crate::preview::vt_output::DecodeScope::begin(vf.display as usize);\n'
    patch('client.rs', handle, guard + handle)
    completed = b'                if res.as_ref().is_ok_and(|x| *x) {'
    patch('client.rs', completed, b'''                #[cfg(target_os = "macos")]
                let res = if native.is_some_and(|scope| scope.finish(res.is_ok())) {
                    self.rgb.w = 0;
                    self.rgb.h = 0;
                    Ok(true)
                } else { res };
''' + completed)
    # Call the original decoder entry point, including its handling of HEVC reference errors.
    rust = vendor + 'src/ffmpeg_ram/decode.rs'
    patch(rust, b'impl std::fmt::Display for DecodeFrame', (snippets/'borrow.rs').read_bytes() + b'\nimpl std::fmt::Display for DecodeFrame')
    scrap = '../libs/scrap/src/common/'
    name = scrap + 'hwcodec.rs'
    payload = (snippets/'convert.rs').read_bytes() + (snippets/'parity.rs').read_bytes() + b'\n'
    install_conversion(patch, name, (engine_src/name).read_bytes(), payload)
    patch('../libs/scrap/Cargo.toml', b'[features]\n', b'[features]\npreview-vt-planes = []\n')
    name = scrap + 'codec.rs'
    anchor = b'            for image in decoder.decode(&h264.data)? {'
    old_experiment = b'''            #[cfg(target_os = "macos")]
            { ret |= decoder.decode_into_rgb(&h264.data, rgb)?; }
            #[cfg(not(target_os = "macos"))]
''' + anchor
    selected = b'''            #[cfg(all(target_os = "macos", feature = "preview-vt-planes"))]
            { ret |= decoder.decode_into_rgb(&h264.data, rgb)?; }
            #[cfg(not(all(target_os = "macos", feature = "preview-vt-planes")))]
''' + anchor
    source = (engine_src/name).read_bytes()
    patch(name, old_experiment if old_experiment in source else anchor, selected)
    start = b'i420: &mut Vec<u8>,\n    ) -> ResultType<bool> {\n        '
    current = start + b'#[cfg(target_os = "macos")]\n        let _ = i420;\n        '
    end = b'let mut ret = false;\n        for h264 in'
    patch(name, (current if current + end in source else start) + end,
          start + b'#[cfg(all(target_os = "macos", feature = "preview-vt-planes"))]\n        let _ = i420;\n        ' + end)
