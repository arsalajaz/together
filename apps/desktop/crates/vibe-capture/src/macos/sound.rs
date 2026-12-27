//! What Core Audio knows about a microphone.

use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectPropertyAddress, kAudioDevicePropertyNominalSampleRate,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
};
use std::ptr::NonNull;

/// Samples per second of a device with this number. Wireless headsets record at a low rate, and
/// the system makes more samples of them for everybody who asks for more.
pub fn recording_rate(device: u32) -> Option<u32> {
    let mut address = AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyNominalSampleRate,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut rate = 0f64;
    let mut size = size_of::<f64>() as u32;
    // SAFETY: the property is an `f64`, and everything pointed to lives until the call returns.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut rate).cast(),
        )
    };
    (status == 0 && rate > 0.0).then_some(rate as u32)
}
