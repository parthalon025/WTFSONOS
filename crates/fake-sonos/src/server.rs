//! Just enough HTTP and SSDP. Written by hand so that faults can break the protocol itself.

use std::sync::{Arc, Mutex};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};

use crate::{Event, Fault, Request, Shared, lock, services, state::escape};

const SERVER: &str = "Linux UPnP/1.0 Sonos/99.9-99999 (FAKE)";

pub(crate) struct Page {
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

pub(crate) async fn serve(listener: TcpListener, player: String, shared: Arc<Mutex<Shared>>) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(answer(stream, player.clone(), shared.clone()));
    }
}

struct Incoming {
    method: String,
    path: String,
    soap_action: String,
    body: String,
}

async fn answer(mut stream: TcpStream, player: String, shared: Arc<Mutex<Shared>>) {
    let Some(incoming) = read(&mut stream).await else { return };
    let fault = lock(&shared).faults.get(&player).cloned();
    if let Some(Fault::Slow(delay)) = fault {
        tokio::time::sleep(delay).await;
    }
    let mut fault = fault;
    let response = if incoming.method == "GET" {
        match services::page(&lock(&shared).household, &player, &incoming.path) {
            Some(page) => http(200, page.content_type, &page.body),
            None => http(404, "text/html", b"Not Found"),
        }
    } else if fault == Some(Fault::UpnpOff) {
        http(403, "text/html", b"")
    } else {
        let (status, body, lost) = control(&shared, &player, &incoming);
        if lost {
            fault = Some(Fault::HangsUp);
        }
        http(status, "text/xml; charset=\"utf-8\"", body.as_bytes())
    };
    let _ = match fault {
        Some(Fault::HangsUp) => Ok(()),
        Some(Fault::Garbage) => stream.write_all(&http(200, "text/html", b"<html>?")).await,
        _ => stream.write_all(&response).await,
    };
    let _ = stream.shutdown().await;
}

async fn read(stream: &mut TcpStream) -> Option<Incoming> {
    let mut bytes = Vec::new();
    let head_end = loop {
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let header = |name: &str| {
        head.lines()
            .skip(1)
            .filter_map(|l| l.split_once(':'))
            .find_map(|(n, v)| n.eq_ignore_ascii_case(name).then(|| v.trim().to_owned()))
    };
    let length: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let body_start = head_end + 4;
    while bytes.len() < body_start + length {
        if stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    }
    let mut first = head.lines().next()?.split(' ');
    Some(Incoming {
        method: first.next()?.to_owned(),
        path: first.next()?.to_owned(),
        soap_action: header("soapaction").unwrap_or_default(),
        body: String::from_utf8(bytes[body_start..body_start + length].to_vec()).ok()?,
    })
}

fn http(status: u16, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status} x\r\nServer: {SERVER}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

/// Handles one SOAP request the way a strict speaker would. True when the answer gets lost.
fn control(all: &Arc<Mutex<Shared>>, player: &str, incoming: &Incoming) -> (u16, String, bool) {
    let Some((service, action, mut args)) = parse(incoming) else {
        return (400, String::new(), false);
    };
    let mut shared = lock(all);
    let supported = shared.household.player(player).services().contains(&service.as_str());
    if services::control_path(&service) != Some(incoming.path.as_str()) || !supported {
        return (404, String::new(), false);
    }

    let needs_instance =
        matches!(service.as_str(), "AVTransport" | "RenderingControl" | "GroupRenderingControl");
    let has_instance = args.first().is_some_and(|(n, v)| n == "InstanceID" && v == "0");
    if has_instance {
        args.remove(0);
    }
    let request = Request {
        room: shared.household.player(player).name.clone(),
        player: player.to_owned(),
        service,
        action,
        args,
    };
    shared.requests.push(request.clone());

    let mut result =
        if needs_instance == has_instance { None } else { Some(Err(services::INVALID_ARGS)) };
    if let Some(Fault::Refuses { action, code, times }) = shared.faults.get_mut(player)
        && *action == request.action
        && *times > 0
    {
        *times -= 1;
        result = Some(Err(*code));
    }
    let mut lost = false;
    for event in due(&mut shared, &request.action) {
        match event {
            Event::Meanwhile(change) => change(&mut shared.household),
            Event::Refuses(code) => result = Some(Err(code)),
            Event::LosesAnswer => lost = true,
            Event::NeverArrives => return (500, String::new(), true),
            Event::ActsLater(delay) => {
                let all = all.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let _ = services::control(&mut lock(&all).household, &request);
                });
                return (500, String::new(), true);
            }
        }
    }
    let result = result.unwrap_or_else(|| services::control(&mut shared.household, &request));
    let (status, body) = match result {
        Ok(values) => {
            let values: String =
                values.iter().map(|(n, v)| format!("<{n}>{}</{n}>", escape(v))).collect();
            let (action, service) = (&request.action, &request.service);
            let urn = format!("urn:schemas-upnp-org:service:{service}:1");
            (
                200,
                envelope(&format!(
                    "<u:{action}Response xmlns:u=\"{urn}\">{values}</u:{action}Response>"
                )),
            )
        }
        Err(code) => (
            500,
            envelope(&format!(
                "<s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail>\
                 <UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode></UPnPError>\
                 </detail></s:Fault>"
            )),
        ),
    };
    (status, body, lost)
}

/// The events planned for this request, and one request less to wait for the others.
fn due(shared: &mut Shared, action: &str) -> Vec<Event> {
    let mut due = Vec::new();
    for mut planned in std::mem::take(&mut shared.planned) {
        let any = planned.action == "*" && action != "GetZoneGroupState";
        match (any || planned.action == action, planned.skip) {
            (true, 0) => due.push(planned.event),
            (same, _) => {
                planned.skip -= usize::from(same);
                shared.planned.push(planned);
            }
        }
    }
    due
}

fn envelope(content: &str) -> String {
    format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>{content}</s:Body></s:Envelope>"
    )
}

type Args = Vec<(String, String)>;

/// Service, action and arguments. The SOAPACTION header must agree with the body.
fn parse(incoming: &Incoming) -> Option<(String, String, Args)> {
    let document = roxmltree::Document::parse(&incoming.body).ok()?;
    let call =
        document.descendants().find(|n| n.tag_name().name() == "Body")?.first_element_child()?;
    let (urn, action) = (call.tag_name().namespace()?, call.tag_name().name());
    if incoming.soap_action != format!("\"{urn}#{action}\"") {
        return None;
    }
    let service = urn.strip_prefix("urn:schemas-upnp-org:service:")?.strip_suffix(":1")?;
    let args = call
        .children()
        .filter(|n| n.is_element())
        .map(|n| (n.tag_name().name().to_owned(), n.text().unwrap_or_default().to_owned()))
        .collect();
    Some((service.to_owned(), action.to_owned(), args))
}

pub(crate) async fn answer_searches(socket: UdpSocket, shared: Arc<Mutex<Shared>>) {
    let mut buffer = [0; 2048];
    while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
        let search = String::from_utf8_lossy(&buffer[..length]).into_owned();
        if !search.starts_with("M-SEARCH * HTTP/1.1") || !search.contains("ZonePlayer:1") {
            continue;
        }
        let answers: Vec<_> = {
            let shared = lock(&shared);
            let online = |id: &str| shared.faults.get(id) != Some(&Fault::Offline);
            shared
                .household
                .players
                .iter()
                .filter(|p| online(&p.id))
                .map(|p| {
                    format!(
                        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\nEXT:\r\n\
                         LOCATION: {}\r\nSERVER: {SERVER}\r\n\
                         ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\
                         USN: uuid:{}::urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n",
                        p.location(),
                        p.id
                    )
                })
                .collect()
        };
        for answer in answers {
            let _ = socket.send_to(answer.as_bytes(), from).await;
        }
    }
}
