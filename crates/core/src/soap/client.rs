use std::{net::SocketAddr, str::FromStr, time::Duration};

use reqwest::{StatusCode, header};

use super::{
    Args, Service,
    xml::{Answer, envelope, parse_answer},
};
use crate::error::{Error, Result};

/// Nothing a speaker sends comes close to this. It bounds memory if something else answers.
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Actions the spec forbids. They install firmware, are meant for speaker-to-speaker use, or sound
/// an alarm. Checked here because every request passes through here.
const NEVER_CALLED: [&str; 7] = [
    "BeginSoftwareUpdate",
    "BecomeGroupCoordinator",
    "BecomeGroupCoordinatorAndSource",
    "ChangeCoordinator",
    "AddMember",
    "RemoveMember",
    "RunAlarm",
];

#[derive(Debug, Clone)]
pub struct SoapClient {
    http: reqwest::Client,
    timeout: Duration,
    loopback_only: bool,
}

impl SoapClient {
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(4);

    /// `timeout` covers a whole request, connection included.
    pub fn new(timeout: Duration) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            // Shorter, so a speaker that is gone is told apart from one that is slow to answer.
            .connect_timeout(timeout / 2)
            // Speakers are on the local network: a system proxy or a redirect is never right.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| Error::System(e.to_string()))?;
        Ok(Self { http, timeout, loopback_only: crate::loopback_only() })
    }

    /// Sends one request, once.
    /// `InstanceID` is added where the service needs it.
    pub async fn call(
        &self,
        speaker: SocketAddr,
        service: Service,
        action: &str,
        args: Args<'_>,
    ) -> Result<SoapResponse, SoapError> {
        if NEVER_CALLED.contains(&action) {
            return Err(SoapError::Forbidden);
        }
        let response = self
            .request(reqwest::Method::POST, speaker, service.control_path())?
            .header(header::CONTENT_TYPE, "text/xml; charset=\"utf-8\"")
            .header(
                "SOAPACTION",
                format!("\"urn:schemas-upnp-org:service:{}:1#{action}\"", service.name()),
            )
            .body(envelope(service, action, args))
            .send()
            .await
            .map_err(|e| self.transport_error(&e))?;

        let status = response.status();
        if status == StatusCode::FORBIDDEN && is_sonos(&response) {
            return Err(SoapError::UpnpDisabled);
        }
        // UPnP reports its own errors with status 500 and a body worth reading.
        if !status.is_success() && status != StatusCode::INTERNAL_SERVER_ERROR {
            return Err(SoapError::Http(status.as_u16()));
        }
        let body = self.read_body(response).await?;
        let xml = String::from_utf8_lossy(&body);
        match parse_answer(&xml, action) {
            Ok(Answer::Arguments(args)) => Ok(SoapResponse(args)),
            Ok(Answer::Fault(code)) => Err(SoapError::Fault(code)),
            Err(_) if !status.is_success() => Err(SoapError::Http(status.as_u16())),
            Err(reason) => Err(SoapError::BadResponse(reason)),
        }
    }

    /// Reads a plain page such as `/xml/device_description.xml`. Returns its content type and body.
    pub async fn get(
        &self,
        speaker: SocketAddr,
        path_and_query: &str,
    ) -> Result<(String, Vec<u8>), SoapError> {
        let response = self
            .request(reqwest::Method::GET, speaker, path_and_query)?
            .send()
            .await
            .map_err(|e| self.transport_error(&e))?;
        if !response.status().is_success() {
            return Err(SoapError::Http(response.status().as_u16()));
        }
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        Ok((content_type, self.read_body(response).await?))
    }

    fn request(
        &self,
        method: reqwest::Method,
        speaker: SocketAddr,
        path: &str,
    ) -> Result<reqwest::RequestBuilder, SoapError> {
        if self.loopback_only && !speaker.ip().is_loopback() {
            return Err(SoapError::Forbidden);
        }
        // Without the slash, "@host" in a path would send the request somewhere else.
        if !path.starts_with('/') {
            return Err(SoapError::Forbidden);
        }
        Ok(self.http.request(method, format!("http://{speaker}{path}")))
    }

    async fn read_body(&self, mut response: reqwest::Response) -> Result<Vec<u8>, SoapError> {
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| self.transport_error(&e))? {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(SoapError::BadResponse("too long".to_owned()));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    fn transport_error(&self, error: &reqwest::Error) -> SoapError {
        if error.is_connect() {
            SoapError::NotConnected
        } else if error.is_timeout() {
            SoapError::TimedOut(self.timeout)
        } else {
            SoapError::Interrupted
        }
    }
}

/// With UPnP switched off, a speaker answers 403 and still names itself in the `Server` header.
fn is_sonos(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(header::SERVER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|server| server.contains("Sonos/"))
}

/// Why one request failed. `Household` turns it into an [`Error`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SoapError {
    /// The request never reached a speaker, so sending it again is safe.
    #[error("no connection")]
    NotConnected,
    /// The speaker may or may not have acted.
    #[error("no answer within {0:?}")]
    TimedOut(Duration),
    /// The speaker may or may not have acted.
    #[error("connection closed early")]
    Interrupted,
    #[error("UPnP is switched off")]
    UpnpDisabled,
    #[error("UPnP error {0}")]
    Fault(u16),
    #[error("HTTP status {0}")]
    Http(u16),
    #[error("bad response: {0}")]
    BadResponse(String),
    /// Blocked by WTFSONOS before sending.
    #[error("request not allowed")]
    Forbidden,
}

impl SoapError {
    pub fn explain(self, service: Service, action: &str) -> Error {
        match self {
            Self::NotConnected | Self::Interrupted => Error::Unreachable,
            Self::TimedOut(after) => Error::TimedOut(after),
            Self::UpnpDisabled => Error::UpnpDisabled,
            Self::Fault(code) => match (service, code) {
                (Service::AvTransport, 701) => Error::TransitionUnavailable,
                (Service::AvTransport, 711) => Error::InvalidSeek,
                (Service::AvTransport, 712) => Error::PlayModeUnsupported,
                (Service::AvTransport, 714) => Error::UnsupportedFormat,
                (Service::AvTransport, 1028) => Error::ListChanged,
                (Service::ContentDirectory, 701) => Error::ItemNotFound,
                _ => Error::Refused { action: action.to_owned(), code },
            },
            Self::Http(status) => Error::BadResponse(format!("{action}, HTTP status {status}")),
            Self::BadResponse(reason) => Error::BadResponse(format!("{action}, {reason}")),
            Self::Forbidden => Error::NotSupported(format!("the request {action}")),
        }
    }
}

/// The output arguments of an action, unescaped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoapResponse(Vec<(String, String)>);

impl SoapResponse {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn text(&self, name: &str) -> Result<&str> {
        self.get(name).ok_or_else(|| Error::BadResponse(format!("{name} is missing")))
    }

    pub fn number<T: FromStr>(&self, name: &str) -> Result<T> {
        let text = self.text(name)?;
        text.trim().parse().map_err(|_| Error::BadResponse(format!("{name} is not a number")))
    }

    /// Reads the "0" and "1" that UPnP uses, and the "On" and "Off" of DeviceProperties.
    pub fn flag(&self, name: &str) -> Result<bool> {
        match self.text(name)?.trim() {
            "1" | "true" | "True" | "On" => Ok(true),
            "0" | "false" | "False" | "Off" => Ok(false),
            _ => Err(Error::BadResponse(format!("{name} is not on or off"))),
        }
    }
}
