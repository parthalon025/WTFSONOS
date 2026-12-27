//! SOAP over HTTP to one speaker. Knows nothing about rooms: see `household` for that.

mod client;
mod service;
mod xml;

pub use client::{SoapClient, SoapError, SoapResponse};
pub use service::Service;
pub use xml::escape;

/// Argument names and unescaped values, in the order the service lists them.
pub type Args<'a> = &'a [(&'a str, &'a str)];
