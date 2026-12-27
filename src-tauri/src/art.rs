//! Album art for the windows, at `http://art.localhost/<encoded ArtId>`. The core fetches it, from
//! known speakers only. Nothing else can be loaded through this address.

use std::borrow::Cow;

use percent_encoding::percent_decode_str;
use tauri::{
    AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder, async_runtime,
    http::{Method, Request, Response, StatusCode, header},
};
use wtfsonos_core::types::ArtId;

use crate::AppState;

pub const SCHEME: &str = "art";

/// SVG is not here, because it can carry scripts.
const IMAGES: [&str; 6] =
    ["image/jpeg", "image/jpg", "image/png", "image/gif", "image/webp", "image/bmp"];

type Answer = Response<Cow<'static, [u8]>>;

pub fn respond<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    async_runtime::spawn(async move { responder.respond(answer(&app, &request).await) });
}

pub async fn answer<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Answer {
    if request.method() != Method::GET {
        return refuse(StatusCode::METHOD_NOT_ALLOWED);
    }
    let encoded = request.uri().path().trim_start_matches('/');
    let Ok(id) = percent_decode_str(encoded).decode_utf8() else {
        return refuse(StatusCode::NOT_FOUND);
    };
    let Some(state) = app.try_state::<AppState>() else { return refuse(StatusCode::NOT_FOUND) };
    match state.controller.load_art(ArtId(id.into_owned())).await {
        Ok(art) if IMAGES.contains(&art.content_type.as_str()) => Response::builder()
            .header(header::CONTENT_TYPE, art.content_type)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "private, max-age=3600")
            .body(art.bytes.into())
            .unwrap_or_else(|_| refuse(StatusCode::NOT_FOUND)),
        _ => refuse(StatusCode::NOT_FOUND),
    }
}

fn refuse(status: StatusCode) -> Answer {
    let mut answer = Response::new(Cow::Borrowed(&[][..]));
    *answer.status_mut() = status;
    answer
}
