use super::*;
use ::windows::{
    Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        Media::{Audio::*, Multimedia::WAVE_FORMAT_IEEE_FLOAT},
        System::{Com::*, WinRT::{*, Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop}},
    },
    core::{BSTR, Error, Interface, factory},
};

pub(super) fn capture(requests: mpsc::Receiver<(Look, oneshot::Sender<Result<Frame, Refused>>)>) -> WinResult<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut device = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
        let device = device.unwrap();
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        let factory = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let _ = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|op| op.join());
        for (look, tx) in requests {
            let result = match look {
                Look::Window(id) if !IsWindow(Some(HWND(id as _))).as_bool() => Err(Refused::Gone),
                _ => frame(look, &factory, &device, &winrt).map_err(|_| Refused::Unsupported),
            };
            let _ = tx.send(result);
        }
    }
    Ok(())
}

fn frame(look: Look, factory: &IGraphicsCaptureItemInterop, device: &ID3D11Device, winrt: &IDirect3DDevice) -> WinResult<Frame> {
    let (item, mut area): (GraphicsCaptureItem, Rect) = unsafe {
        match look {
            Look::Screen => {
                let mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
                let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
                GetMonitorInfoW(mon, &mut info).ok()?;
                (factory.CreateForMonitor(mon)?, rect(info.rcMonitor))
            }
            Look::Window(id) => {
                let hwnd = HWND(id as _);
                (factory.CreateForWindow(hwnd)?, bounds(hwnd)?)
            }
        }
    };
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(winrt,
        DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, item.Size()?)?;
    let session = pool.CreateCaptureSession(&item)?;
    session.SetIsCursorCaptureEnabled(false)?;
    let _ = session.SetIsBorderRequired(false);
    let (tx, rx) = mpsc::channel();
    let token = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
        let _ = tx.send(());
        Ok(())
    }))?;
    session.StartCapture()?;
    let arrived = rx.recv_timeout(Duration::from_secs(2));
    pool.RemoveFrameArrived(token)?;
    let frame = arrived.map_err(|_| Error::from_hresult(E_FAIL)).and_then(|_| pool.TryGetNextFrame());
    session.Close()?;
    let frame = frame?;
    let size = frame.ContentSize()?;
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    let (w, h, mut rgba) = unsafe {
        let texture: ID3D11Texture2D = access.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        let ctx = device.GetImmediateContext()?;
        ctx.CopyResource(&staging, &texture);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let w = desc.Width.min(size.Width as u32);
        let h = desc.Height.min(size.Height as u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = map.pData.cast::<u8>().add((map.RowPitch * y) as usize);
            rgba.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
        }
        ctx.Unmap(&staging, 0);
        (w, h, rgba)
    };
    frame.Close()?;
    pool.Close()?;
    for pixel in rgba.chunks_exact_mut(4) { pixel.swap(0, 2); }
    area.w = w as f64;
    area.h = h as f64;
    Ok(Frame { look, area, w, h, rgba })
}

fn microphones() -> WinResult<Vec<(String, IMMDevice)>> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let default = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok();
        let devices = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut result = Vec::new();
        for i in 0..devices.GetCount()? {
            let device = devices.Item(i)?;
            let value = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
            let name = BSTR::try_from(&value)?.to_string();
            if let Some(default) = &default {
                let a = default.GetId()?;
                let b = device.GetId()?;
                let first = a.as_wide() == b.as_wide();
                CoTaskMemFree(Some(a.0.cast()));
                CoTaskMemFree(Some(b.0.cast()));
                if first {
                    result.insert(0, (name, device));
                    continue;
                }
            }
            result.push((name, device));
        }
        Ok(result)
    }
}

impl Mic {
    pub fn list() -> Vec<String> {
        unsafe {
            let init = CoInitializeEx(None, COINIT_MULTITHREADED);
            let list = microphones().unwrap_or_default().into_iter().map(|(name, _)| name).collect();
            if init.is_ok() { CoUninitialize(); }
            list
        }
    }

    pub fn open(name: Option<&str>, mut on_audio: impl FnMut(&[f32]) + Send + 'static, on_lost: impl FnOnce(String) + Send + 'static) -> Result<Self, String> {
        let name = name.map(str::to_owned);
        let (tx, rx) = mpsc::channel();
        let stop = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.to_string())?.0 as usize;
        let thread = thread::spawn(move || {
            let mut run = || -> WinResult<()> { unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                let (_, device) = microphones()?.into_iter().find(|(n, _)| name.as_ref().is_none_or(|v| v == n))
                    .ok_or_else(|| Error::from_hresult(ERROR_NOT_FOUND.to_hresult()))?;
                let ready = Owned::new(CreateEventW(None, false, false, None)?);
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_IEEE_FLOAT as _, nChannels: 1, nSamplesPerSec: 16000,
                    nAvgBytesPerSec: 64000, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0,
                };
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK |
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    0, 0, &format, None)?;
                client.SetEventHandle(*ready)?;
                let audio: IAudioCaptureClient = client.GetService()?;
                let silence = vec![0f32; client.GetBufferSize()? as usize];
                client.Start()?;
                let _ = tx.send(Ok(()));
                // An unplugged device may never signal again, so a second without sound asks it, which fails.
                while matches!(WaitForMultipleObjects(&[HANDLE(stop as _), *ready], false, 1000).0, woke if woke == WAIT_OBJECT_0.0 + 1 || woke == WAIT_TIMEOUT.0) {
                    while audio.GetNextPacketSize()? > 0 {
                        let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                        audio.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                            on_audio(&silence[..n as usize]);
                        } else {
                            on_audio(std::slice::from_raw_parts(data.cast(), n as usize));
                        }
                        audio.ReleaseBuffer(n)?;
                    }
                }
                client.Stop()
            }};
            // After the start nobody reads the channel: a failure then is a lost microphone.
            if let Err(e) = run() && tx.send(Err(e.to_string())).is_err() { on_lost(e.to_string()) }
        });
        let mic = Self { stop, thread: Some(thread) };
        rx.recv().map_err(|e| e.to_string())??;
        Ok(mic)
    }

}

impl Drop for Mic {
    fn drop(&mut self) {
        unsafe {
            let stop = Owned::new(HANDLE(self.stop as _));
            let _ = SetEvent(*stop);
            let _ = self.thread.take().unwrap().join();
        }
    }
}
