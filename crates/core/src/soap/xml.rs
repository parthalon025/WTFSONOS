use std::fmt::Write;

use super::{Args, Service};

/// Escapes text for an XML element or attribute, and drops characters XML 1.0 forbids.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // A literal CR would be read back as LF.
            '\r' => out.push_str("&#13;"),
            '\t' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'.. => {
                out.push(c);
            }
            _ => {}
        }
    }
    out
}

pub(super) fn envelope(service: Service, action: &str, args: Args<'_>) -> String {
    let mut body = format!(
        concat!(
            r#"<?xml version="1.0" encoding="utf-8"?>"#,
            r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" "#,
            r#"s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body>"#,
            r#"<u:{} xmlns:u="urn:schemas-upnp-org:service:{}:1">"#
        ),
        action,
        service.name()
    );
    let instance = service.takes_instance_id().then_some(("InstanceID", "0"));
    for (name, value) in instance.iter().chain(args) {
        // Writing to a String cannot fail.
        let _ = write!(body, "<{name}>{}</{name}>", escape(value));
    }
    let _ = write!(body, "</u:{action}></s:Body></s:Envelope>");
    body
}

pub(super) enum Answer {
    Arguments(Vec<(String, String)>),
    Fault(u16),
}

pub(super) fn parse_answer(xml: &str, action: &str) -> Result<Answer, String> {
    let document = roxmltree::Document::parse(xml).map_err(|e| format!("invalid XML: {e}"))?;
    let content = document
        .descendants()
        .find(|n| n.tag_name().name() == "Body")
        .and_then(|body| body.first_element_child())
        .ok_or("no SOAP body")?;
    if content.tag_name().name() == "Fault" {
        return content
            .descendants()
            .find(|n| n.tag_name().name() == "errorCode")
            .and_then(|n| n.text()?.trim().parse().ok())
            .map(Answer::Fault)
            .ok_or_else(|| "a fault without an error code".to_owned());
    }
    if content.tag_name().name().strip_suffix("Response") != Some(action) {
        return Err(format!("not an answer to {action}"));
    }
    Ok(Answer::Arguments(
        content
            .children()
            .filter(|n| n.is_element())
            .map(|n| (n.tag_name().name().to_owned(), n.text().unwrap_or_default().to_owned()))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_text_survives_a_round_trip() {
        let hostile = "Tom & \"Jerry\" <s:Body> 'x' ]]> \r\n\t é 日本 🎵";
        let xml = envelope(Service::ContentDirectory, "Browse", &[("ObjectID", hostile)]);
        let document = roxmltree::Document::parse(&xml).unwrap();
        let sent = document.descendants().find(|n| n.has_tag_name("ObjectID")).unwrap();
        assert_eq!(sent.text(), Some(hostile));
    }

    #[test]
    fn characters_xml_forbids_are_dropped() {
        assert_eq!(escape("a\u{0}b\u{8}c\u{ffff}"), "abc");
    }

    #[test]
    fn instance_id_comes_first_only_where_it_belongs() {
        let with = envelope(Service::AvTransport, "Play", &[("Speed", "1")]);
        assert!(with.contains(":1\"><InstanceID>0</InstanceID><Speed>1</Speed></u:Play>"));
        assert!(!envelope(Service::AlarmClock, "ListAlarms", &[]).contains("InstanceID"));
    }

    #[test]
    fn an_answer_to_another_action_is_refused() {
        let xml = r#"<s:Envelope xmlns:s="s"><s:Body><u:PauseResponse xmlns:u="u"/></s:Body></s:Envelope>"#;
        assert!(parse_answer(xml, "Play").is_err());
        assert!(parse_answer(xml, "Pause").is_ok());
    }
}
