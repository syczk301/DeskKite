// Inserted into the private Windows GPUI build. The decoder owns its reusable
// output ring; callers must pass a separate, completed, immutable snapshot.
/// A completed BGRA resource imported on a GPUI window’s D3D11 device.
#[derive(Clone, Debug)]
pub struct DirectXVideoFrame {
    pub(crate) device: windows::Win32::Graphics::Direct3D11::ID3D11Device,
    pub(crate) view: windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView,
    size: Size<crate::DevicePixels>,
}

impl DirectXVideoFrame {
    /// Import a completed non-keyed shared BGRA texture on the window's device.
    /// The returned view holds a reference to the imported resource.
    pub fn open(
        device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
        source: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    ) -> anyhow::Result<Self> {
        use windows::{core::Interface, Win32::Graphics::{Direct3D11::*, Dxgi::{Common::*, IDXGIResource}}};
        use anyhow::{ensure, Context};
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        ensure!(desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM
            && desc.Width > 0 && desc.Height > 0 && desc.ArraySize == 1
            && desc.MipLevels == 1 && desc.SampleDesc.Count == 1
            && desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 != 0
            && desc.MiscFlags & D3D11_RESOURCE_MISC_SHARED.0 as u32 != 0,
            "unsupported shared video texture");
        let resource = source.cast::<IDXGIResource>()?;
        // GetSharedHandle returns a legacy resource handle owned by DXGI.
        let handle = unsafe { resource.GetSharedHandle()? };
        let mut imported: Option<ID3D11Texture2D> = None;
        unsafe { device.OpenSharedResource(handle, &mut imported)? };
        let imported = imported.context("missing imported video texture")?;
        let mut view = None;
        unsafe { device.CreateShaderResourceView(&imported, None, Some(&mut view))? };
        Ok(Self {
            device: device.clone(), view: view.context("missing video shader view")?,
            size: crate::size(crate::DevicePixels(i32::try_from(desc.Width)?),
                              crate::DevicePixels(i32::try_from(desc.Height)?)),
        })
    }

    /// Pixel dimensions of the imported texture.
    pub fn size(&self) -> Size<crate::DevicePixels> { self.size }
}
