// The decoder recycles its output textures. Copy on its own immediate context
// before returning to the worker, then hand an immutable resource to GPUI.
extern "C" ID3D11Texture2D *dk_snapshot_texture(ID3D11Texture2D *source,
                                                 UINT *dimensions) {
  if (!source || !dimensions)
    return nullptr;
  D3D11_TEXTURE2D_DESC desc{};
  source->GetDesc(&desc);
  if (!desc.Width || !desc.Height || desc.Width > 16384 || desc.Height > 16384 ||
      desc.ArraySize != 1 || desc.MipLevels != 1 || desc.SampleDesc.Count != 1 ||
      desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM)
    return nullptr;

  ComPtr<ID3D11Device> device;
  source->GetDevice(&device);
  ComPtr<IDXGIDevice2> dxgi;
  if (FAILED(device.As(&dxgi)))
    return nullptr;
  desc.Usage = D3D11_USAGE_DEFAULT;
  desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
  desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED;
  desc.CPUAccessFlags = 0;
  ComPtr<ID3D11Texture2D> copy;
  if (FAILED(device->CreateTexture2D(&desc, nullptr, &copy)))
    return nullptr;
  HANDLE ready = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  if (!ready)
    return nullptr;
  ComPtr<ID3D11DeviceContext> context;
  device->GetImmediateContext(&context);
  context->CopyResource(copy.Get(), source);
  const bool complete = SUCCEEDED(dxgi->EnqueueSetEvent(ready)) &&
                        WaitForSingleObject(ready, 1000) == WAIT_OBJECT_0 &&
                        SUCCEEDED(device->GetDeviceRemovedReason());
  CloseHandle(ready);
  if (!complete)
    return nullptr;
  dimensions[0] = desc.Width;
  dimensions[1] = desc.Height;
  return copy.Detach();
}

extern "C" void dk_release_snapshot(ID3D11Texture2D *snapshot) {
  snapshot->Release();
}
