#if defined(__APPLE__) && TARGET_OS_OSX
// The borrowed planes are valid only inside the synchronous callback.
static bool read_vt_nv12(AVFrame *frame, RamDecodeCallback callback,
                         const void *context, int key) {
  if (frame->format != AV_PIX_FMT_VIDEOTOOLBOX || !frame->data[3])
    return false;
  auto buffer = reinterpret_cast<CVPixelBufferRef>(frame->data[3]);
  const auto format = CVPixelBufferGetPixelFormatType(buffer);
  if ((format != kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange &&
       format != kCVPixelFormatType_420YpCbCr8BiPlanarFullRange) ||
      CVPixelBufferGetPlaneCount(buffer) != 2 || frame->width <= 0 ||
      frame->height <= 0 || frame->width > 16384 || frame->height > 16384)
    return false;

  const size_t w = frame->width, h = frame->height;
  if (CVPixelBufferGetWidthOfPlane(buffer, 0) != w ||
      CVPixelBufferGetHeightOfPlane(buffer, 0) != h ||
      CVPixelBufferGetWidthOfPlane(buffer, 1) != (w + 1) / 2 ||
      CVPixelBufferGetHeightOfPlane(buffer, 1) != (h + 1) / 2)
    return false;
  if (CVPixelBufferLockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess)
    return false;
  struct Unlock {
    CVPixelBufferRef buffer;
    ~Unlock() { CVPixelBufferUnlockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly); }
  } unlock{buffer};
  int stride[AV_NUM_DATA_POINTERS] = {};
  uint8_t *data[AV_NUM_DATA_POINTERS] = {};
  for (size_t plane = 0; plane < 2; ++plane) {
    size_t bytes = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane);
    if (bytes < (plane ? 2 * ((w + 1) / 2) : w) || bytes > INT_MAX / h)
      return false;
    stride[plane] = static_cast<int>(bytes);
    data[plane] = static_cast<uint8_t *>(CVPixelBufferGetBaseAddressOfPlane(buffer, plane));
    if (!data[plane]) return false;
  }
  callback(context, frame->width, frame->height, AV_PIX_FMT_NV12, stride, data, key);
  return true;
}
#endif
