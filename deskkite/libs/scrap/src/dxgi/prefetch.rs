// One DXGI device captures while the encoder uses its own immediate context.
// Two keyed GPU textures bound the number of frames in flight; no desktop
// pixels cross into system memory. A slot is recycled only after encode returns.
use super::*;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

struct Slot {
    texture: ComPtr<ID3D11Texture2D>,
    key: ComPtr<IDXGIKeyedMutex>,
}

impl Slot {
    unsafe fn new(texture: ComPtr<ID3D11Texture2D>) -> io::Result<Self> {
        let mut key = ptr::null_mut();
        wrap_hresult((*texture.0).QueryInterface(&IID_IDXGIKeyedMutex, &mut key))?;
        Ok(Self {
            texture,
            key: ComPtr(key as _),
        })
    }

    fn lock(&self, key: u64) -> io::Result<()> {
        // WAIT_ABANDONED and WAIT_TIMEOUT are nonnegative, but neither grants ownership.
        if unsafe { (*self.key.0).AcquireSync(key, 250) } != S_OK {
            return Err(io::ErrorKind::ConnectionReset.into());
        }
        Ok(())
    }

    fn unlock(&self, key: u64) -> io::Result<()> {
        wrap_hresult(unsafe { (*self.key.0).ReleaseSync(key) })
    }
}

struct Producer {
    duplication: ComPtr<IDXGIOutputDuplication>,
    context: ComPtr<ID3D11DeviceContext>,
    slots: Vec<Slot>,
}

// Created on the controller thread, then exclusively owned by the capture thread.
// The encoder accesses separate interfaces on a different D3D11 device.
unsafe impl Send for Producer {}

impl Producer {
    fn run(
        &self,
        ready: &Sender<io::Result<usize>>,
        free: Receiver<usize>,
        stop: Arc<AtomicBool>,
    ) -> io::Result<()> {
        while let Ok(i) = free.recv() {
            loop {
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                unsafe {
                    let mut info = mem::zeroed();
                    let mut resource = ptr::null_mut();
                    let hr = (*self.duplication.0).AcquireNextFrame(16, &mut info, &mut resource);
                    if hr == DXGI_ERROR_WAIT_TIMEOUT {
                        continue;
                    }
                    wrap_hresult(hr)?;
                    let resource = ComPtr(resource);
                    let changed =
                        info.AccumulatedFrames > 0 && *info.LastPresentTime.QuadPart() != 0;
                    let copy = if changed {
                        self.copy(i, &resource)
                    } else {
                        Ok(())
                    };
                    drop(resource);
                    wrap_hresult((*self.duplication.0).ReleaseFrame())?;
                    copy?;
                    if changed {
                        if ready.send(Ok(i)).is_err() {
                            return Ok(());
                        }
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    unsafe fn copy(&self, i: usize, resource: &ComPtr<IDXGIResource>) -> io::Result<()> {
        let mut texture = ptr::null_mut();
        wrap_hresult((*resource.0).QueryInterface(&IID_ID3D11Texture2D, &mut texture))?;
        let texture = ComPtr(texture as *mut ID3D11Texture2D);
        let slot = &self.slots[i];
        slot.lock(0)?;
        (*self.context.0).CopyResource(slot.texture.0 as _, texture.0 as _);
        slot.unlock(1)
    }
}

pub(super) struct Prefetch {
    ready: Receiver<io::Result<usize>>,
    free: Option<Sender<usize>>,
    held: Option<usize>,
    slots: Vec<Slot>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Prefetch {
    pub(super) fn new(display: &Display, encoder: &ComPtr<ID3D11Device>) -> io::Result<Self> {
        let (producer, slots) = unsafe { Self::open(display, encoder)? };
        let (available, free) = mpsc::channel();
        let (ready, incoming) = mpsc::channel();
        for i in 0..slots.len() {
            available.send(i).unwrap();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let worker = thread::Builder::new()
            .name("dxgi-prefetch".into())
            .spawn(move || {
                if let Err(err) = producer.run(&ready, free, worker_stop) {
                    let _ = ready.send(Err(err));
                }
            })?;
        Ok(Self {
            ready: incoming,
            free: Some(available),
            held: None,
            slots,
            stop,
            worker: Some(worker),
        })
    }

    unsafe fn open(
        display: &Display,
        encoder: &ComPtr<ID3D11Device>,
    ) -> io::Result<(Producer, Vec<Slot>)> {
        let mut device = ptr::null_mut();
        let mut context = ptr::null_mut();
        wrap_hresult(D3D11CreateDevice(
            display.adapter.0 as _,
            D3D_DRIVER_TYPE_UNKNOWN,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            D3D11_SDK_VERSION,
            &mut device,
            ptr::null_mut(),
            &mut context,
        ))?;
        let device = ComPtr(device);
        let context = ComPtr(context);
        let mut dup = ptr::null_mut();
        wrap_hresult(Capturer::duplicate_output(display, device.0, &mut dup))?;
        let duplication = ComPtr(dup);
        let mut output = mem::zeroed();
        (*duplication.0).GetDesc(&mut output);
        if output.ModeDesc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(io::ErrorKind::Unsupported.into());
        }

        let mut desc: D3D11_TEXTURE2D_DESC = mem::zeroed();
        desc.Width = output.ModeDesc.Width;
        desc.Height = output.ModeDesc.Height;
        desc.Format = output.ModeDesc.Format;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.SampleDesc.Count = 1;
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;
        let mut writer = Vec::new();
        let mut reader = Vec::new();
        for _ in 0..2 {
            let mut raw = ptr::null_mut();
            wrap_hresult((*device.0).CreateTexture2D(&desc, ptr::null(), &mut raw))?;
            let texture = ComPtr(raw);
            let mut res = ptr::null_mut();
            wrap_hresult((*texture.0).QueryInterface(&IID_IDXGIResource, &mut res))?;
            let res = ComPtr(res as *mut IDXGIResource);
            let mut handle = ptr::null_mut();
            wrap_hresult((*res.0).GetSharedHandle(&mut handle))?;
            let mut opened = ptr::null_mut();
            wrap_hresult((*encoder.0).OpenSharedResource(
                handle,
                &IID_ID3D11Texture2D,
                &mut opened,
            ))?;
            writer.push(Slot::new(texture)?);
            reader.push(Slot::new(ComPtr(opened as _))?);
        }
        Ok((
            Producer {
                duplication,
                context,
                slots: writer,
            },
            reader,
        ))
    }

    pub(super) fn next(&mut self, timeout: UINT) -> io::Result<*mut c_void> {
        if let Some(i) = self.held.take() {
            self.slots[i].unlock(0)?;
            self.free
                .as_ref()
                .unwrap()
                .send(i)
                .map_err(|_| io::Error::from(io::ErrorKind::ConnectionReset))?;
        }
        let i = self
            .ready
            .recv_timeout(Duration::from_millis(timeout.into()))
            .map_err(|e| match e {
                RecvTimeoutError::Timeout => io::Error::from(io::ErrorKind::WouldBlock),
                RecvTimeoutError::Disconnected => io::Error::from(io::ErrorKind::ConnectionReset),
            })??;
        self.slots[i].lock(1)?;
        self.held = Some(i);
        Ok(self.slots[i].texture.0 as _)
    }
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(i) = self.held.take() {
            let _ = self.slots[i].unlock(0);
        }
        self.free.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
