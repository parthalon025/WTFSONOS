//! Sound outputs of this PC, through the Windows Core Audio interfaces.

use std::{collections::VecDeque, mem::ManuallyDrop, sync::OnceLock, thread, time::Duration};

use wasapi::{Device, Direction, SampleType, StreamMode, WaveFormat};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_DeviceDesc,
        Foundation::{ERROR_NOT_FOUND, PROPERTYKEY},
        Media::Audio::{
            DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED,
            DigitalAudioDisplayDevice, ERole, EndpointFormFactor, IMMDeviceEnumerator,
            MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, SPDIF, eCommunications, eConsole,
            eMultimedia, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage, STGM_READ,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                    PropVariantToUInt32,
                },
            },
            Variant::VT_LPWSTR,
        },
    },
    core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR},
};
use wtfsonos_core::{
    Error, Result,
    types::{AudioOutput, OutputId},
};

use crate::devices::{BYTES_PER_FRAME, Capture, Devices, FRAMES_PER_SECOND, Traits, Usage};

/// How much sound Windows keeps for the capture thread, in units of 100 ns.
const CAPTURE_BUFFER: i64 = 2_000_000;

/// The part of an output's name that a user can change.
static NAME: PROPERTYKEY = PKEY_Device_DeviceDesc;

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Undocumented, and the only way to rename an output or choose the default one. The Windows sound
/// settings use it themselves. The order counts: methods without arguments here are never called and
/// only hold their place.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(
        &self,
        device: PCWSTR,
        effects: BOOL,
        key: *const PROPERTYKEY,
        value: *mut PROPVARIANT,
    ) -> HRESULT;
    fn set_property_value(
        &self,
        device: PCWSTR,
        effects: BOOL,
        key: *const PROPERTYKEY,
        value: *const PROPVARIANT,
    ) -> HRESULT;
    fn set_default_endpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
}

pub(crate) struct WindowsDevices;

impl WindowsDevices {
    fn enumerator(&self) -> Result<IMMDeviceEnumerator> {
        join_com()?;
        // SAFETY: COM is ready on every thread after `join_com`.
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(failed)
    }

    fn device(&self, output: &OutputId) -> Result<Device> {
        let id = HSTRING::from(output.as_str());
        // SAFETY: `id` outlives the call.
        let device = unsafe { self.enumerator()?.GetDevice(&id) }
            .map_err(|e| if is_missing(&e) { Error::ItemNotFound } else { failed(e) })?;
        Device::from_immdevice(device).map_err(failed)
    }

    fn policy(&self) -> Result<IPolicyConfig> {
        join_com()?;
        // SAFETY: COM is ready, and the class implements the interface asked for.
        unsafe { CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL) }.map_err(failed)
    }
}

impl Devices for WindowsDevices {
    fn outputs(&self) -> Result<Vec<AudioOutput>> {
        let states: DEVICE_STATE = DEVICE_STATE(
            DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0,
        );
        let default = self.default_output()?;
        // SAFETY: plain calls on a live interface.
        let devices =
            unsafe { self.enumerator()?.EnumAudioEndpoints(eRender, states) }.map_err(failed)?;
        // SAFETY: as above.
        let count = unsafe { devices.GetCount() }.map_err(failed)?;
        let mut outputs = Vec::new();
        for index in 0..count {
            // SAFETY: `index` is below the count.
            let device = unsafe { devices.Item(index) }.map_err(failed)?;
            // An output can vanish while it is being read. The others still count.
            match describe(device, default.as_ref()) {
                Ok(output) => outputs.push(output),
                Err(error) => tracing::debug!("skipped an output: {error}"),
            }
        }
        outputs.sort_by(|(a, x), (b, y)| a.rank().cmp(&b.rank()).then_with(|| x.name.cmp(&y.name)));
        Ok(outputs.into_iter().map(|(_, output)| output).collect())
    }

    fn default_output(&self) -> Result<Option<OutputId>> {
        // SAFETY: a plain call on a live interface.
        match unsafe { self.enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
            Ok(device) => {
                let device = Device::from_immdevice(device).map_err(failed)?;
                Ok(Some(OutputId(device.get_id().map_err(failed)?)))
            }
            Err(error) if is_missing(&error) => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    fn usage(&self, output: &OutputId) -> Result<Usage> {
        let selected = self.default_output()?.as_ref() == Some(output);
        let peak = self
            .device(output)?
            .get_audiometerinformation()
            .and_then(|meter| meter.get_peak_value())
            .unwrap_or_default();
        Ok(Usage { selected, peak })
    }

    fn name(&self, output: &OutputId) -> Result<String> {
        self.device(output)?.get_description().map_err(failed)
    }

    fn set_name(&self, output: &OutputId, name: &str) -> Result<()> {
        let (id, name_text) = (HSTRING::from(output.as_str()), HSTRING::from(name));
        let value = text_value(&name_text);
        // SAFETY: `id`, the key and `value` outlive the call, which copies them.
        unsafe {
            self.policy()?.set_property_value(
                PCWSTR(id.as_ptr()),
                BOOL(0),
                &NAME,
                &raw const *value,
            )
        }
        .ok()
        .map_err(failed)?;
        // Success only means that the request was passed on to the sound service.
        for _ in 0..20 {
            if self.name(output)? == name {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err(Error::PcAudio("Windows did not accept the new name of the output".to_owned()))
    }

    fn set_default_output(&self, output: &OutputId) -> Result<()> {
        let id = HSTRING::from(output.as_str());
        let policy = self.policy()?;
        for role in [eConsole, eMultimedia, eCommunications] {
            // SAFETY: `id` outlives the call.
            unsafe { policy.set_default_endpoint(PCWSTR(id.as_ptr()), role) }
                .ok()
                .map_err(failed)?;
        }
        Ok(())
    }

    fn capture(&self, output: &OutputId) -> Result<Box<dyn Capture>> {
        let mut client = self.device(output)?.get_iaudioclient().map_err(failed)?;
        // Windows converts whatever the output plays, surround sound included.
        let format = WaveFormat::new(16, 16, SampleType::Int, FRAMES_PER_SECOND as usize, 2, None);
        let mode =
            StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: CAPTURE_BUFFER };
        // Capturing from a playback device is what makes this a loopback stream.
        client.initialize_client(&format, Direction::Capture, mode, None).map_err(failed)?;
        let packets = client.get_audiocaptureclient().map_err(failed)?;
        client.start_stream().map_err(failed)?;
        Ok(Box::new(Loopback { client, packets, queue: VecDeque::new() }))
    }
}

struct Loopback {
    client: wasapi::AudioClient,
    packets: wasapi::AudioCaptureClient,
    queue: VecDeque<u8>,
}

impl Capture for Loopback {
    fn read(&mut self, sound: &mut Vec<u8>) -> Result<()> {
        while self.packets.get_next_packet_size().map_err(failed)?.is_some_and(|frames| frames > 0)
        {
            self.packets.read_from_device_to_deque(&mut self.queue).map_err(failed)?;
        }
        debug_assert_eq!(self.queue.len() % BYTES_PER_FRAME, 0);
        sound.extend(self.queue.drain(..));
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

fn describe(
    device: wasapi::IMMDevice,
    default: Option<&OutputId>,
) -> Result<(Traits, AudioOutput)> {
    // SAFETY: a plain call on a live interface.
    let active = unsafe { device.GetState() }.map_err(failed)? == DEVICE_STATE_ACTIVE;
    // SAFETY: the property store and the value live until the end of the block.
    let form = unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_AudioEndpoint_FormFactor))
            .and_then(|value| PropVariantToUInt32(&value))
    };
    let form = form.ok().and_then(|form| i32::try_from(form).ok()).map(EndpointFormFactor);
    let device = Device::from_immdevice(device).map_err(failed)?;
    let id = OutputId(device.get_id().map_err(failed)?);
    let is_default = default == Some(&id);
    let peak = if active {
        device.get_audiometerinformation().and_then(|meter| meter.get_peak_value())
    } else {
        Ok(0.0)
    };
    let traits = Traits {
        active,
        is_default,
        audible: Usage { selected: is_default, peak: peak.unwrap_or_default() }.audible(),
        digital: form == Some(SPDIF) || form == Some(DigitalAudioDisplayDevice),
    };
    let name = device.get_friendlyname().map_err(failed)?;
    Ok((traits, AudioOutput { id, name, is_default, active }))
}

/// Keeps COM ready in the whole process, so that calls work on any thread.
fn join_com() -> Result<()> {
    static JOINED: OnceLock<windows::core::Result<()>> = OnceLock::new();
    // SAFETY: the use count is never given back, so COM stays ready until the process ends.
    let joined = JOINED.get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(|_| ()));
    joined.clone().map_err(failed)
}

/// A property value that borrows `text`. It must not be cleared: Windows does not own the text.
fn text_value(text: &HSTRING) -> ManuallyDrop<PROPVARIANT> {
    ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { pwszVal: PWSTR(text.as_ptr().cast_mut()) },
            }),
        },
    })
}

fn is_missing(error: &windows::core::Error) -> bool {
    error.code() == ERROR_NOT_FOUND.to_hresult()
}

fn failed(error: impl std::fmt::Display) -> Error {
    // Windows ends its messages with a full stop, and so does `Error`.
    Error::PcAudio(error.to_string().trim_end_matches(['.', ' ']).to_owned())
}

/// These read this PC's sound devices and change nothing. Run them by hand:
/// `cargo test -p wtfsonos-pc-audio -- --ignored windows::`.
#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    #[ignore = "reads the sound devices of this PC"]
    fn outputs_are_listed_with_the_default_marked() {
        let outputs = WindowsDevices.outputs().unwrap();
        assert!(!outputs.is_empty());
        assert_eq!(outputs.iter().filter(|o| o.is_default).count(), 1);
        assert!(outputs.is_sorted_by_key(|o| !o.active));
        for output in outputs.iter().filter(|o| o.active) {
            assert!(output.name.starts_with(&WindowsDevices.name(&output.id).unwrap()));
            assert_eq!(WindowsDevices.usage(&output.id).unwrap().selected, output.is_default);
        }
    }

    #[test]
    #[ignore = "reads the sound devices of this PC"]
    fn an_output_that_was_removed_is_told_apart() {
        let removed = "{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}".into();
        assert_eq!(WindowsDevices.name(&removed), Err(Error::ItemNotFound));
    }

    /// Reading a name through the undocumented interface proves its class, id and method order.
    #[test]
    #[ignore = "reads the sound devices of this PC"]
    fn the_undocumented_interface_reads_the_same_name() {
        let output = WindowsDevices.default_output().unwrap().unwrap();
        let id = HSTRING::from(output.as_str());
        let mut value = PROPVARIANT::default();
        // SAFETY: every argument outlives the call.
        unsafe {
            WindowsDevices.policy().unwrap().get_property_value(
                PCWSTR(id.as_ptr()),
                BOOL(0),
                &NAME,
                &raw mut value,
            )
        }
        .ok()
        .unwrap();
        assert_eq!(value.vt(), VT_LPWSTR);
        assert_eq!(value.to_string(), WindowsDevices.name(&output).unwrap());
    }

    #[test]
    #[ignore = "reads the sound devices of this PC"]
    fn the_default_output_can_be_captured() {
        let output = WindowsDevices.default_output().unwrap().unwrap();
        let mut capture = WindowsDevices.capture(&output).unwrap();
        let (started, mut sound) = (Instant::now(), Vec::new());
        while started.elapsed() < Duration::from_secs(1) {
            thread::sleep(Duration::from_millis(10));
            capture.read(&mut sound).unwrap();
        }
        assert_eq!(sound.len() % BYTES_PER_FRAME, 0);
        let milliseconds = sound.len() / BYTES_PER_FRAME / 48;
        // Nothing at all when no program plays.
        assert!(milliseconds < 1_300, "{milliseconds} ms of sound in a second");
        let audible = WindowsDevices.usage(&output).unwrap().audible();
        assert!(!audible || sound.iter().any(|b| *b != 0));
        println!("{milliseconds} ms of sound in a second, audible: {audible}");
    }
}
