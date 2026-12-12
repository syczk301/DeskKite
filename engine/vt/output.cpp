#if defined(__APPLE__) && TARGET_OS_OSX
// Only the Preview video worker which opted in can divert a frame from FFmpeg.
struct PreviewSurfaceOutput {
  bool active = false;
  CVPixelBufferRef latest = nullptr;
  void clear() {
    if (latest) CVPixelBufferRelease(latest);
    latest = nullptr;
  }
  ~PreviewSurfaceOutput() { clear(); }
};
static thread_local PreviewSurfaceOutput dk_surface_output;

extern "C" void dk_vt_begin_output() {
  dk_surface_output.clear();
  dk_surface_output.active = true;
}
extern "C" CVPixelBufferRef dk_vt_end_output() {
  dk_surface_output.active = false;
  auto result = dk_surface_output.latest;
  dk_surface_output.latest = nullptr;
  return result; // +1. Caller releases after the last GPU use.
}

static bool dk_offer_surface(AVFrame *frame) {
  if (!dk_surface_output.active) return false;
  dk_surface_output.clear(); // A CPU fallback can supersede a native frame.
  if (frame->format != AV_PIX_FMT_VIDEOTOOLBOX || !frame->data[3] ||
      frame->crop_left || frame->crop_right || frame->crop_top || frame->crop_bottom)
    return false;
  auto buffer = reinterpret_cast<CVPixelBufferRef>(frame->data[3]);
  // The Metal shader outputs SDR. Preserve the conventional path for HDR or
  // nonstandard matrix encodings until a matching color pipeline is available.
  if (frame->color_trc == AVCOL_TRC_SMPTE2084 || frame->color_trc == AVCOL_TRC_ARIB_STD_B67)
    return false;
  CFTypeRef transfer = CVBufferGetAttachment(buffer, kCVImageBufferTransferFunctionKey, nullptr);
  if (transfer && (CFEqual(transfer, kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ) ||
                   CFEqual(transfer, kCVImageBufferTransferFunction_ITU_R_2100_HLG)))
    return false;
  CFTypeRef matrix = CVBufferGetAttachment(buffer, kCVImageBufferYCbCrMatrixKey, nullptr);
  if (matrix && !CFEqual(matrix, kCVImageBufferYCbCrMatrix_ITU_R_601_4) &&
      !CFEqual(matrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2) &&
      !CFEqual(matrix, kCVImageBufferYCbCrMatrix_ITU_R_2020))
    return false;
  if (!matrix && frame->colorspace != AVCOL_SPC_UNSPECIFIED &&
      frame->colorspace != AVCOL_SPC_SMPTE170M && frame->colorspace != AVCOL_SPC_BT470BG)
    return false;
  auto format = CVPixelBufferGetPixelFormatType(buffer);
  if ((format != kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange &&
       format != kCVPixelFormatType_420YpCbCr8BiPlanarFullRange) ||
      !CVPixelBufferGetIOSurface(buffer) || CVPixelBufferGetPlaneCount(buffer) != 2)
    return false;
  const size_t width = CVPixelBufferGetWidth(buffer), height = CVPixelBufferGetHeight(buffer);
  if (!width || !height || width > 16384 || height > 16384 || width * height > 33554432 ||
      width != static_cast<size_t>(frame->width) || height != static_cast<size_t>(frame->height) ||
      CVPixelBufferGetWidthOfPlane(buffer, 0) != width ||
      CVPixelBufferGetHeightOfPlane(buffer, 0) != height ||
      CVPixelBufferGetWidthOfPlane(buffer, 1) != (width + 1) / 2 ||
      CVPixelBufferGetHeightOfPlane(buffer, 1) != (height + 1) / 2)
    return false;
  dk_surface_output.latest = CVPixelBufferRetain(buffer);
  return true;
}
#endif
