//! Pages a player serves to plain GET requests.

use crate::{
    server::Page,
    services::control_path,
    state::{Household, Player, escape},
};

/// A PNG of one transparent pixel.
const PIXEL: [u8; 67] = [
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R', 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I', b'D', b'A', b'T',
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N',
    b'D', 0xae, 0x42, 0x60, 0x82,
];

pub(crate) fn page(h: &Household, id: &str, path: &str) -> Option<Page> {
    let p = h.player(id);
    let xml = |body: String| Page { content_type: "text/xml", body: body.into_bytes() };
    match path.split('?').next()? {
        "/xml/device_description.xml" => Some(xml(description(p))),
        "/status/batterystatus" => {
            let status = p.battery.map_or_else(String::new, |(level, charging)| {
                let source = if charging { "SONOS_CHARGING_RING" } else { "BATTERY" };
                format!(
                    "<LocalBatteryStatus><Data name=\"Health\">GREEN</Data><Data name=\"Level\">{level}</Data><Data name=\"Temperature\">NORMAL</Data><Data name=\"PowerSource\">{source}</Data></LocalBatteryStatus>"
                )
            });
            Some(xml(format!("<?xml version=\"1.0\" ?><ZPSupportInfo>{status}</ZPSupportInfo>")))
        }
        "/getaa" => Some(Page { content_type: "image/png", body: PIXEL.to_vec() }),
        _ => None,
    }
}

fn description(p: &Player) -> String {
    let services = p.services();
    let list = |wanted: fn(&str) -> bool| -> String {
        services
            .iter()
            .filter(|s| wanted(s))
            .map(|s| {
                let path = control_path(s).unwrap_or("/Unused/Control");
                let event = path.replace("/Control", "/Event");
                format!(
                    "<service><serviceType>urn:schemas-upnp-org:service:{s}:1</serviceType><serviceId>urn:upnp-org:serviceId:{s}</serviceId><controlURL>{path}</controlURL><eventSubURL>{event}</eventSubURL><SCPDURL>/xml/{s}1.xml</SCPDURL></service>"
                )
            })
            .collect()
    };
    let renderer = |s: &str| {
        ["AVTransport", "RenderingControl", "GroupRenderingControl", "Queue"].contains(&s)
    };
    let server = list(|s| s == "ContentDirectory");
    let root = list(|s| {
        !["AVTransport", "RenderingControl", "GroupRenderingControl", "Queue", "ContentDirectory"]
            .contains(&s)
    });
    let renderer = list(renderer);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?><root xmlns=\"urn:schemas-upnp-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:ZonePlayer:1</deviceType><friendlyName>{name}</friendlyName><manufacturer>Sonos, Inc.</manufacturer><modelNumber>{number}</modelNumber><modelDescription>{model}</modelDescription><modelName>{model}</modelName>{features}<softwareVersion>99.9-99999</softwareVersion><hardwareVersion>1.0.0.0-1.0</hardwareVersion><serialNum>FAKE</serialNum><UDN>uuid:{id}</UDN><displayVersion>99.9</displayVersion><roomName>{name}</roomName><displayName>{short}</displayName><serviceList>{root}</serviceList><deviceList><device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType><serviceList>{server}</serviceList></device><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><serviceList>{renderer}</serviceList></device></deviceList></device></root>",
        name = escape(&p.name),
        number = p.model.number,
        model = escape(p.model.name),
        short = escape(p.model.name.trim_start_matches("Sonos ")),
        id = p.id,
        features = features(p),
    )
}

/// The capability words: line-in (1), and stereo pair, crossover, portable and height (3).
fn features(p: &Player) -> String {
    let (one, three) = match p.model.number {
        "S45" => (0x2000, 0x0010_0010),
        "S24" => (0x2, 0x22),
        "S44" => (0, 0x82),
        "S36" => (0, 0),
        _ => (0, 0x2),
    };
    format!("<feature1>0x{one:08x}</feature1><feature3>0x{three:08x}</feature3>")
}
