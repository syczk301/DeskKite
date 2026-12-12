"""Wait for the Windows decoder's GPU work without coarse Sleep(1) polling."""

def install(patch):
    source = "../libs/vendor/hwcodec/cpp/common/platform/win/win.cpp"
    patch(source, b"#include <dxgi.h>", b"#include <dxgi.h>\n#include <dxgi1_2.h>")
    fallback = b"    if (attempts > SPIN_ATTEMPTS)\n      Sleep(SLEEP_INTERVAL_MS);"
    patch(source, fallback, b"""    if (attempts == SPIN_ATTEMPTS) {
      ComPtr<IDXGIDevice2> dxgi;
      if (SUCCEEDED(device_.As(&dxgi))) {
        HANDLE ready = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (ready) {
          DWORD wait = WAIT_FAILED;
          if (SUCCEEDED(dxgi->EnqueueSetEvent(ready))) {
            const auto remaining = DECODE_TIMEOUT_MS - util::elapsed_ms(start);
            wait = WaitForSingleObject(ready, remaining > 0 ? static_cast<DWORD>(remaining) : 0);
          }
          CloseHandle(ready);
          if (wait == WAIT_TIMEOUT)
            break;
          // DXGI also signals on removal, which is a failed decode.
          if (wait == WAIT_OBJECT_0)
            return SUCCEEDED(device_->GetDeviceRemovedReason());
        }
      }
    }
""" + fallback)
