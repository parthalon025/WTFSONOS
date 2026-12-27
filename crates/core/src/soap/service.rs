/// The UPnP services WTFSONOS uses. SystemProperties and GroupManagement are left out on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    AlarmClock,
    AudioIn,
    AvTransport,
    ContentDirectory,
    DeviceProperties,
    GroupRenderingControl,
    HtControl,
    MusicServices,
    RenderingControl,
    ZoneGroupTopology,
}

impl Service {
    pub const ALL: [Self; 10] = [
        Self::AlarmClock,
        Self::AudioIn,
        Self::AvTransport,
        Self::ContentDirectory,
        Self::DeviceProperties,
        Self::GroupRenderingControl,
        Self::HtControl,
        Self::MusicServices,
        Self::RenderingControl,
        Self::ZoneGroupTopology,
    ];

    /// The name used in service types, as in `urn:schemas-upnp-org:service:<name>:1`.
    pub fn name(self) -> &'static str {
        match self {
            Self::AlarmClock => "AlarmClock",
            Self::AudioIn => "AudioIn",
            Self::AvTransport => "AVTransport",
            Self::ContentDirectory => "ContentDirectory",
            Self::DeviceProperties => "DeviceProperties",
            Self::GroupRenderingControl => "GroupRenderingControl",
            Self::HtControl => "HTControl",
            Self::MusicServices => "MusicServices",
            Self::RenderingControl => "RenderingControl",
            Self::ZoneGroupTopology => "ZoneGroupTopology",
        }
    }

    pub fn control_path(self) -> &'static str {
        match self {
            Self::AlarmClock => "/AlarmClock/Control",
            Self::AudioIn => "/AudioIn/Control",
            Self::AvTransport => "/MediaRenderer/AVTransport/Control",
            Self::ContentDirectory => "/MediaServer/ContentDirectory/Control",
            Self::DeviceProperties => "/DeviceProperties/Control",
            Self::GroupRenderingControl => "/MediaRenderer/GroupRenderingControl/Control",
            Self::HtControl => "/HTControl/Control",
            Self::MusicServices => "/MusicServices/Control",
            Self::RenderingControl => "/MediaRenderer/RenderingControl/Control",
            Self::ZoneGroupTopology => "/ZoneGroupTopology/Control",
        }
    }

    /// These services take `InstanceID` 0 as the first argument of every action.
    pub(super) fn takes_instance_id(self) -> bool {
        matches!(self, Self::AvTransport | Self::GroupRenderingControl | Self::RenderingControl)
    }
}
