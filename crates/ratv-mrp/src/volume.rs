//! Volume and mute state of the connected device and its output devices.

use crate::proto::{
    AvOutputDeviceDescriptor, DeviceInfoMessage, GetVolumeControlCapabilitiesResultMessage,
    GetVolumeMutedResultMessage, GetVolumeResultMessage, UpdateOutputDeviceMessage,
    VolumeControlAvailabilityMessage, VolumeControlCapabilitiesDidChangeMessage,
    VolumeDidChangeMessage, VolumeMutedDidChangeMessage,
};
use crate::{Envelope, Error};

/// Volume of the connected device.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Volume {
    /// Level from 0.0 to 1.0. `None` when volume control is not available.
    /// A device level outside 0.0 to 1.0 is limited to it. A level that is
    /// not finite is not taken; the old level stays.
    pub level: Option<f32>,
    /// True when muted. `None` when volume control is not available.
    pub muted: Option<bool>,
    /// False when the device cannot change the volume, for example with HDMI audio without CEC.
    pub available: Option<bool>,
    /// Capability flags as sent by the device.
    pub capabilities: Option<i32>,
    /// AirPlay output devices in the group of the connected device, for example `HomePods`.
    pub outputs: Vec<OutputDevice>,
}

/// AirPlay output device in a group.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct OutputDevice {
    /// UID used in volume and output messages.
    pub uid: String,
    /// Name shown to users.
    pub name: String,
    /// Level from 0.0 to 1.0, when known. A device level outside 0.0 to 1.0
    /// is limited to it. A level that is not finite is not taken.
    pub volume: Option<f32>,
    /// True when muted, when known.
    pub muted: Option<bool>,
}

/// Output device UID used for volume messages: the cluster id if the device is in a group.
#[must_use]
pub fn output_device_uid(info: &DeviceInfoMessage) -> Option<&str> {
    info.cluster_id.as_deref().or(info.device_uid.as_deref())
}

/// UID of the device itself in output device lists, the same as AirPlay `psi`:
/// `device_uid`, else `unique_identifier`. It differs from
/// [`output_device_uid`] when the device is in a group.
#[must_use]
pub fn own_output_uid(info: &DeviceInfoMessage) -> Option<&str> {
    info.device_uid
        .as_deref()
        .or(info.unique_identifier.as_deref())
}

/// Tracks the volume of the connected device from MRP messages.
#[derive(Debug, Default)]
pub struct VolumeState {
    uid: Option<String>,
    volume: Volume,
}

impl VolumeState {
    /// Creates an empty state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Output device UID from the last device info.
    #[must_use]
    pub fn output_device_uid(&self) -> Option<&str> {
        self.uid.as_deref()
    }

    /// Current volume.
    #[must_use]
    pub const fn volume(&self) -> &Volume {
        &self.volume
    }

    /// Sets the connected device and its output devices from its device info.
    /// Returns true if the output devices changed.
    pub fn set_device(&mut self, info: &DeviceInfoMessage) -> bool {
        let uid = output_device_uid(info);
        if self.uid.as_deref() != uid {
            self.uid = uid.map(str::to_owned);
        }
        // The device itself plays audio only when it leads the group and is no proxy.
        let own = (info.is_group_leader == Some(true) && info.is_proxy_group_player != Some(true))
            .then_some((own_output_uid(info), info.name.as_str()));
        let grouped = info
            .grouped_devices
            .iter()
            .map(|d| (d.device_uid.as_deref(), d.name.as_str()));
        let devices = own.into_iter().chain(grouped);
        if same_outputs(&self.volume.outputs, devices.clone()) {
            return false;
        }
        let old = std::mem::take(&mut self.volume.outputs);
        for (uid, name) in devices {
            // A UID that is listed again is skipped: the first entry counts.
            let Some(uid) = uid else { continue };
            if self.volume.outputs.iter().any(|o| o.uid == uid) {
                continue;
            }
            // Keep known volumes of devices that stay in the group.
            let known = old.iter().find(|o| o.uid == uid);
            self.volume.outputs.push(OutputDevice {
                uid: uid.to_owned(),
                name: name.to_owned(),
                volume: known.and_then(|o| o.volume),
                muted: known.and_then(|o| o.muted),
            });
        }
        self.volume.outputs != old
    }

    /// Updates the state from a message. Returns true if the volume changed.
    pub fn apply(&mut self, env: &Envelope) -> Result<bool, Error> {
        // Most messages are not about volume, so only the small fields are
        // copied. Changes to the output devices are tracked in `outputs`.
        let old = self.levels();
        let mut outputs = false;
        if env.is::<DeviceInfoMessage>() {
            outputs = self.set_device(&env.payload()?);
        } else if env.is::<VolumeDidChangeMessage>() {
            let msg: VolumeDidChangeMessage = env.payload()?;
            let level = level(msg.volume);
            if self.is_ours(msg.output_device_uid.as_deref()) {
                self.volume.level = level.or(self.volume.level);
            }
            if let Some(o) = self.output(msg.output_device_uid.as_deref()) {
                outputs = update(&mut o.volume, level);
            }
        } else if env.is::<VolumeMutedDidChangeMessage>() {
            let msg: VolumeMutedDidChangeMessage = env.payload()?;
            if self.is_ours(msg.output_device_uid.as_deref()) {
                self.volume.muted = msg.is_muted.or(self.volume.muted);
            }
            if let Some(o) = self.output(msg.output_device_uid.as_deref()) {
                outputs = update(&mut o.muted, msg.is_muted);
            }
        } else if env.is::<VolumeControlAvailabilityMessage>() {
            self.set_capabilities(&env.payload()?);
        } else if env.is::<VolumeControlCapabilitiesDidChangeMessage>() {
            let msg: VolumeControlCapabilitiesDidChangeMessage = env.payload()?;
            if let Some(caps) = msg.capabilities
                && self.is_ours(msg.output_device_uid.as_deref())
            {
                self.set_capabilities(&caps);
            }
        } else if env.is::<UpdateOutputDeviceMessage>() {
            let msg: UpdateOutputDeviceMessage = env.payload()?;
            outputs = self.update_output_devices(&msg);
        } else if env.is::<GetVolumeControlCapabilitiesResultMessage>() {
            let msg: GetVolumeControlCapabilitiesResultMessage = env.payload()?;
            if let Some(caps) = msg.capabilities {
                self.set_capabilities(&caps);
            }
        } else if env.is::<GetVolumeResultMessage>() {
            let msg: GetVolumeResultMessage = env.payload()?;
            self.volume.level = level(msg.volume).or(self.volume.level);
        } else if env.is::<GetVolumeMutedResultMessage>() {
            let msg: GetVolumeMutedResultMessage = env.payload()?;
            self.volume.muted = msg.is_muted.or(self.volume.muted);
        } else {
            return Ok(false);
        }
        // The device reports level 0 when it has no volume control.
        if self.volume.available == Some(false) {
            self.volume.level = None;
            self.volume.muted = None;
        }
        Ok(outputs || self.levels() != old)
    }

    /// The fields of [`Volume`] other than the output devices.
    const fn levels(&self) -> (Option<f32>, Option<bool>, Option<bool>, Option<i32>) {
        let v = &self.volume;
        (v.level, v.muted, v.available, v.capabilities)
    }

    /// Takes volumes from the output device list. Returns true if an output
    /// device changed.
    fn update_output_devices(&mut self, msg: &UpdateOutputDeviceMessage) -> bool {
        let devices = if msg.cluster_aware_output_devices.is_empty() {
            &msg.output_devices
        } else {
            &msg.cluster_aware_output_devices
        };
        let mut changed = false;
        // The first entry for a UID counts, as for the connected device below.
        for o in &mut self.volume.outputs {
            let uid = Some(o.uid.as_str());
            if let Some(d) = devices
                .iter()
                .find(|d| d.unique_identifier.as_deref() == uid)
            {
                changed |= update(&mut o.volume, level(d.volume));
                changed |= update(&mut o.muted, d.volume_muted);
            }
        }
        let Some(ours) = self.uid.as_deref() else {
            return changed;
        };
        let Some(d) = devices
            .iter()
            .find(|d: &&AvOutputDeviceDescriptor| d.unique_identifier.as_deref() == Some(ours))
        else {
            return changed;
        };
        let v = &mut self.volume;
        v.level = level(d.volume).or(v.level);
        v.muted = d.volume_muted.or(v.muted);
        v.available = d.is_volume_control_available.or(v.available);
        v.capabilities = d.volume_capabilities.or(v.capabilities);
        changed
    }

    fn set_capabilities(&mut self, msg: &VolumeControlAvailabilityMessage) {
        self.volume.available = msg.volume_control_available.or(self.volume.available);
        self.volume.capabilities = msg.volume_capabilities.or(self.volume.capabilities);
    }

    /// Output device with this UID.
    fn output(&mut self, uid: Option<&str>) -> Option<&mut OutputDevice> {
        let uid = uid?;
        self.volume.outputs.iter_mut().find(|o| o.uid == uid)
    }

    /// Messages without a UID are for the connected device.
    fn is_ours(&self, uid: Option<&str>) -> bool {
        match (uid, &self.uid) {
            (Some(uid), Some(ours)) => uid == ours,
            _ => true,
        }
    }
}

/// True if `devices` gives the same outputs as `outputs`, by the rules of
/// [`VolumeState::set_device`].
fn same_outputs<'a>(
    outputs: &[OutputDevice],
    devices: impl Iterator<Item = (Option<&'a str>, &'a str)>,
) -> bool {
    let mut n = 0;
    for (uid, name) in devices {
        let Some(uid) = uid else { continue };
        if outputs[..n].iter().any(|o| o.uid == uid) {
            continue;
        }
        match outputs.get(n) {
            Some(o) if o.uid == uid && o.name == name => n += 1,
            _ => return false,
        }
    }
    n == outputs.len()
}

/// A level from the device, limited to 0.0 to 1.0, or `None` if it is not
/// finite. The caller then keeps the old level. -0.0 becomes 0.0.
fn level(value: Option<f32>) -> Option<f32> {
    value
        .filter(|l| l.is_finite())
        // `+ 0.0` turns -0.0 into 0.0.
        .map(|l| l.clamp(0.0, 1.0) + 0.0)
}

/// Sets `field` to `value` if `value` is set. Returns true if it changed.
fn update<T: PartialEq + Copy>(field: &mut Option<T>, value: Option<T>) -> bool {
    let new = value.or(*field);
    let changed = *field != new;
    *field = new;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Payload;
    use crate::envelope::test_envelope;

    fn env<P: Payload>(p: &P) -> Envelope {
        test_envelope(p, None)
    }

    fn connected() -> VolumeState {
        let mut s = VolumeState::new();
        let info = DeviceInfoMessage {
            device_uid: Some("tv".into()),
            ..Default::default()
        };
        s.apply(&env(&info)).unwrap();
        s
    }

    #[test]
    fn uid_prefers_cluster() {
        let mut info = DeviceInfoMessage {
            device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert_eq!(output_device_uid(&info), Some("tv"));
        info.cluster_id = Some("group".into());
        assert_eq!(output_device_uid(&info), Some("group"));
    }

    #[test]
    fn own_uid_ignores_cluster() {
        let mut info = DeviceInfoMessage {
            unique_identifier: Some("id".into()),
            cluster_id: Some("group".into()),
            ..Default::default()
        };
        assert_eq!(own_output_uid(&info), Some("id"));
        info.device_uid = Some("tv".into());
        assert_eq!(own_output_uid(&info), Some("tv"));
        info = DeviceInfoMessage::default();
        assert_eq!(own_output_uid(&info), None);
    }

    #[test]
    fn volume_changes() {
        let mut s = connected();
        assert_eq!(s.output_device_uid(), Some("tv"));
        let msg = VolumeDidChangeMessage {
            volume: Some(0.4),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.volume().level, Some(0.4));
        // Same value again is no change.
        assert!(!s.apply(&env(&msg)).unwrap());

        // Other output devices are ignored.
        let other = VolumeDidChangeMessage {
            volume: Some(0.9),
            output_device_uid: Some("speaker".into()),
            ..Default::default()
        };
        assert!(!s.apply(&env(&other)).unwrap());
        assert_eq!(s.volume().level, Some(0.4));

        // A level that is not finite is not taken, and is no change.
        let nan = VolumeDidChangeMessage {
            volume: Some(f32::NAN),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(!s.apply(&env(&nan)).unwrap());
        assert_eq!(s.volume().level, Some(0.4));
        // A level above 1.0 is limited.
        let high = VolumeDidChangeMessage {
            volume: Some(3.0),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(s.apply(&env(&high)).unwrap());
        assert_eq!(s.volume().level, Some(1.0));
        // A level below 0.0 is limited.
        let low = VolumeDidChangeMessage {
            volume: Some(-0.5),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(s.apply(&env(&low)).unwrap());
        assert_eq!(s.volume().level, Some(0.0));
        // -0.0 is stored as 0.0.
        let minus_zero = VolumeDidChangeMessage {
            volume: Some(-0.0),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(!s.apply(&env(&minus_zero)).unwrap());
        assert!(s.volume().level.unwrap().is_sign_positive());
    }

    #[test]
    fn mute_and_results() {
        let mut s = connected();
        let muted = VolumeMutedDidChangeMessage {
            is_muted: Some(true),
            output_device_uid: None,
        };
        assert!(s.apply(&env(&muted)).unwrap());
        assert_eq!(s.volume().muted, Some(true));

        let level = GetVolumeResultMessage { volume: Some(0.7) };
        assert!(s.apply(&env(&level)).unwrap());
        let muted = GetVolumeMutedResultMessage {
            is_muted: Some(false),
        };
        assert!(s.apply(&env(&muted)).unwrap());
        assert_eq!(
            s.volume(),
            &Volume {
                level: Some(0.7),
                muted: Some(false),
                ..Volume::default()
            }
        );
    }

    #[test]
    fn output_devices() {
        let mut s = connected();
        let device = |uid: &str, volume| AvOutputDeviceDescriptor {
            unique_identifier: Some(uid.into()),
            volume: Some(volume),
            volume_muted: Some(false),
            is_volume_control_available: Some(true),
            volume_capabilities: Some(3),
            ..Default::default()
        };
        let msg = UpdateOutputDeviceMessage {
            output_devices: vec![device("speaker", 0.9), device("tv", 0.25)],
            ..Default::default()
        };
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(
            s.volume(),
            &Volume {
                level: Some(0.25),
                muted: Some(false),
                available: Some(true),
                capabilities: Some(3),
                outputs: Vec::new(),
            }
        );
    }

    #[test]
    fn group_outputs() {
        let mut s = VolumeState::new();
        let member = |uid: &str, name: &str| DeviceInfoMessage {
            device_uid: Some(uid.into()),
            name: name.into(),
            ..Default::default()
        };
        let info = DeviceInfoMessage {
            unique_identifier: Some("mrp-id".into()),
            device_uid: Some("tv".into()),
            name: "Living Room".into(),
            is_group_leader: Some(true),
            grouped_devices: vec![member("hp1", "Kitchen")],
            ..Default::default()
        };
        assert!(s.apply(&env(&info)).unwrap());
        let names: Vec<_> = s.volume().outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Living Room", "Kitchen"]);
        // A UID listed again, also the own UID, is skipped: the first entry counts.
        let mut twice = info.clone();
        twice.grouped_devices = vec![
            member("hp1", "Kitchen"),
            member("hp1", "Other"),
            member("tv", "Again"),
        ];
        let mut t = VolumeState::new();
        assert!(t.apply(&env(&twice)).unwrap());
        let names: Vec<_> = t.volume().outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Living Room", "Kitchen"]);
        assert!(!t.apply(&env(&twice)).unwrap());
        // A device without a UID is skipped.
        let mut no_uid = twice.clone();
        no_uid
            .grouped_devices
            .insert(0, DeviceInfoMessage::default());
        assert!(!t.apply(&env(&no_uid)).unwrap());
        // A new UID for volume messages alone does not change the outputs.
        let mut clustered = twice.clone();
        clustered.cluster_id = Some("group".into());
        assert!(!t.apply(&env(&clustered)).unwrap());
        assert_eq!(t.output_device_uid(), Some("group"));
        // A device that joins, a new order, a new name, and a device that
        // leaves, are changes.
        let mut joined = twice.clone();
        joined.grouped_devices.push(member("hp3", "Bedroom"));
        assert!(t.apply(&env(&joined)).unwrap());
        assert_eq!(t.volume().outputs.len(), 3);
        joined.grouped_devices.reverse();
        assert!(t.apply(&env(&joined)).unwrap());
        let names: Vec<_> = t.volume().outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Living Room", "Bedroom", "Other"]);
        joined.grouped_devices[0].name = "Bedroom 2".into();
        assert!(t.apply(&env(&joined)).unwrap());
        assert_eq!(t.volume().outputs[1].name, "Bedroom 2");
        let mut renamed = twice;
        renamed.grouped_devices[0].name = "Kitchen 2".into();
        assert!(t.apply(&env(&renamed)).unwrap());
        assert_eq!(t.volume().outputs[1].name, "Kitchen 2");
        renamed.grouped_devices.clear();
        assert!(t.apply(&env(&renamed)).unwrap());
        assert_eq!(t.volume().outputs.len(), 1);

        // Volume of another device goes to its output, not to the connected device.
        let msg = VolumeDidChangeMessage {
            volume: Some(0.6),
            output_device_uid: Some("hp1".into()),
            ..Default::default()
        };
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.volume().level, None);
        assert_eq!(s.volume().outputs[1].volume, Some(0.6));
        // The same values again change nothing.
        assert!(!s.apply(&env(&msg)).unwrap());
        assert!(!s.apply(&env(&info)).unwrap());

        // A UID listed twice: the first entry counts, so the same message
        // again is no change.
        let twice = UpdateOutputDeviceMessage {
            output_devices: ["hp1", "hp1"]
                .iter()
                .zip([0.1, 0.2])
                .map(|(uid, volume)| AvOutputDeviceDescriptor {
                    unique_identifier: Some((*uid).into()),
                    volume: Some(volume),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        assert!(s.apply(&env(&twice)).unwrap());
        assert_eq!(s.volume().outputs[1].volume, Some(0.1));
        assert!(!s.apply(&env(&twice)).unwrap());
        assert!(s.apply(&env(&msg)).unwrap());

        // A second speaker joins; the first keeps its volume.
        let mut info = info;
        info.grouped_devices.push(member("hp2", "Bedroom"));
        assert!(s.apply(&env(&info)).unwrap());
        assert_eq!(s.volume().outputs.len(), 3);
        assert_eq!(s.volume().outputs[1].volume, Some(0.6));

        // A proxy is not an output itself.
        info.is_proxy_group_player = Some(true);
        assert!(s.apply(&env(&info)).unwrap());
        assert_eq!(s.volume().outputs[0].uid, "hp1");
    }

    #[test]
    fn capabilities() {
        let mut s = connected();
        let caps = VolumeControlAvailabilityMessage {
            volume_control_available: Some(true),
            volume_capabilities: Some(3),
        };
        assert!(s.apply(&env(&caps)).unwrap());
        let changed = VolumeControlCapabilitiesDidChangeMessage {
            capabilities: Some(VolumeControlAvailabilityMessage {
                volume_control_available: Some(false),
                volume_capabilities: Some(0),
            }),
            output_device_uid: Some("tv".into()),
            ..Default::default()
        };
        assert!(s.apply(&env(&changed)).unwrap());
        assert_eq!(s.volume().available, Some(false));
        assert_eq!(s.volume().capabilities, Some(0));

        // Without volume control the level is unknown, also when the device reports one.
        let level = GetVolumeResultMessage { volume: Some(0.0) };
        assert!(!s.apply(&env(&level)).unwrap());
        assert_eq!(s.volume().level, None);
    }
}
