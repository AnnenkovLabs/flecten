use super::*;
use objc2_audio_toolbox::{AudioUnitSetProperty, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global};
use objc2_avf_audio::*;
use objc2_av_foundation::{AVCaptureDeviceDiscoverySession, AVCaptureDevicePosition,
    AVCaptureDeviceTypeExternal, AVCaptureDeviceTypeMicrophone};
use objc2_core_audio::*;
use std::cell::{Cell, RefCell};

fn devices() -> Vec<Retained<AVCaptureDevice>> {
    unsafe {
        let audio = AVMediaTypeAudio.unwrap();
        let default = AVCaptureDevice::defaultDeviceWithMediaType(audio).map(|d| d.uniqueID());
        let types = NSArray::from_slice(&[AVCaptureDeviceTypeMicrophone, AVCaptureDeviceTypeExternal]);
        let session = AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &types, Some(audio), AVCaptureDevicePosition::Unspecified);
        let mut devices: Vec<_> = session.devices().iter().collect();
        devices.sort_by_key(|d| Some(d.uniqueID()) != default);
        devices
    }
}

impl Mic {
    pub fn list() -> Vec<String> {
        devices().iter().map(|d| unsafe { d.localizedName().to_string() }).collect()
    }

    // shortcut: a device change of the engine is not watched; observe AVAudioEngineConfigurationChangeNotification if it happens.
    pub fn open(name: Option<&str>, on_audio: impl FnMut(&[f32]) + Send + 'static, _: impl FnOnce(String) + Send + 'static) -> Result<Self, String> {
        unsafe {
            let device = devices().into_iter().find(|d| name.is_none_or(|n| d.localizedName().to_string() == n))
                .ok_or("Microphone not found.")?;
            let engine = AVAudioEngine::new();
            let input = engine.inputNode();
            if name.is_some() {
                let uid = device.uniqueID();
                let address = AudioObjectPropertyAddress {
                    mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain,
                };
                let mut id = 0u32;
                let mut size = size_of::<u32>() as u32;
                let status = AudioObjectGetPropertyData(kAudioObjectSystemObject as u32, NonNull::from(&address),
                    size_of_val(&uid) as u32, (&raw const uid).cast(), NonNull::from(&mut size), NonNull::from(&mut id).cast());
                if status != 0 || AudioUnitSetProperty(input.audioUnit(), kAudioOutputUnitProperty_CurrentDevice,
                    kAudioUnitScope_Global, 0, (&raw const id).cast(), size) != 0 {
                    return Err("Could not select the microphone.".into());
                }
            }
            let format = input.outputFormatForBus(0);
            let mono = AVAudioFormat::initStandardFormatWithSampleRate_channels(AVAudioFormat::alloc(), 16000., 1).unwrap();
            let converter = AVAudioConverter::initFromFormat_toFormat(AVAudioConverter::alloc(), &format, &mono)
                .ok_or("Could not convert microphone audio to 16 kHz.")?;
            converter.setDownmix(true);
            let output = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &mono, 4096).unwrap();
            let callback = RefCell::new(on_audio);
            let tap = RcBlock::new(move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
                let sent = Cell::new(false);
                let supply = RcBlock::new(move |_: u32, mut status: NonNull<AVAudioConverterInputStatus>| {
                    if sent.replace(true) {
                        *status.as_mut() = AVAudioConverterInputStatus::NoDataNow;
                        std::ptr::null_mut::<AVAudioBuffer>()
                    } else {
                        *status.as_mut() = AVAudioConverterInputStatus::HaveData;
                        buffer.as_ptr().cast()
                    }
                });
                loop {
                    let status = converter.convertToBuffer_error_withInputFromBlock(&output, None, RcBlock::as_ptr(&supply));
                    if status == AVAudioConverterOutputStatus::Error { break }
                    if output.frameLength() > 0 {
                        let samples = std::slice::from_raw_parts((*output.floatChannelData()).as_ptr(), output.frameLength() as usize);
                        callback.borrow_mut()(samples);
                    }
                    if status != AVAudioConverterOutputStatus::HaveData { break }
                }
            });
            input.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), RcBlock::as_ptr(&tap));
            engine.startAndReturnError().map_err(|e| e.localizedDescription().to_string())?;
            Ok(Self { engine })
        }
    }

}

impl Drop for Mic {
    fn drop(&mut self) {
        unsafe {
            self.engine.stop();
            self.engine.inputNode().removeTapOnBus(0);
        }
    }
}
