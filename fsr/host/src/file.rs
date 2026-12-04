//! A handler's [`HttpResponse::file`](snapfire_fsr_runtime::HttpResponse::file), read as it is sent, answering a
//! `Range` request with only the bytes asked for.

use std::io::{Read, Seek, SeekFrom};

use bytes::Bytes;
use http::{HeaderValue, Response, StatusCode, header};
use http_body_util::{BodyExt, StreamBody};

use crate::Body;
use crate::edge::{text_response, with_headers};

/// How much of the file one read takes.
const CHUNK: u64 = 256 * 1024;

/// The one stretch of bytes a `Range` header asks for, as the first and last byte. `None` when the header is not one
/// this answers: not in bytes, more than one stretch or not numbers. `Err` when it asks only for bytes past the end.
fn asked(range: &str, length: u64) -> Option<Result<(u64, u64), ()>> {
  let spec = range.trim().strip_prefix("bytes=")?.trim();
  if spec.contains(',') {
    return None;
  }
  let (first, last) = spec.split_once('-')?;
  let (first, last) = (first.trim(), last.trim());
  let stretch = match (first.is_empty(), last.is_empty()) {
    (true, true) => return None,
    (true, false) => {
      let tail: u64 = last.parse().ok()?;
      if tail == 0 || length == 0 {
        return Some(Err(()));
      }
      (length.saturating_sub(tail), length - 1)
    }
    (false, open) => {
      let from: u64 = first.parse().ok()?;
      let to: u64 = if open { u64::MAX } else { last.parse().ok()? };
      if to < from {
        return None;
      }
      if from >= length {
        return Some(Err(()));
      }
      (from, to.min(length - 1))
    }
  };
  Some(Ok(stretch))
}

/// The bytes from `from` for `length`, read a chunk at a time off the async threads.
fn streamed(file: std::fs::File, from: u64, length: u64) -> Body {
  let chunks = futures_util::stream::unfold((Some(file), from, length), |(file, at, left)| async move {
    let mut file = file?;
    if left == 0 {
      return None;
    }
    let take = left.min(CHUNK);
    let read = tokio::task::spawn_blocking(move || {
      let mut buffer = vec![0u8; take as usize];
      let result = file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(&mut buffer));
      (file, result.map(|_| buffer))
    })
    .await;
    match read {
      Ok((file, Ok(buffer))) => Some((Ok(http_body::Frame::data(Bytes::from(buffer))), (Some(file), at + take, left - take))),
      Ok((_, Err(e))) => Some((Err(e), (None, at, 0))),
      Err(e) => Some((Err(std::io::Error::other(e)), (None, at, 0))),
    }
  });
  StreamBody::new(chunks).boxed_unsync()
}

/// The response for a handler's file answer. `answered`'s headers go out as given, less the file's path.
pub(crate) fn file_response(answered: snapfire_fsr_runtime::HttpResponse, path: &str, range: Option<&str>) -> Response<Body> {
  let opened = std::fs::File::open(path).and_then(|file| file.metadata().map(|facts| (file, facts.len())));
  let Ok((file, length)) = opened else {
    return text_response(StatusCode::NOT_FOUND, "no such file".to_owned());
  };
  let kept: Vec<(String, String)> = answered.headers.into_iter().filter(|(name, _)| !name.eq_ignore_ascii_case(snapfire_fsr_runtime::response::FILE_HEADER)).collect();
  let (status, from, sent, stretch) = match range.and_then(|range| asked(range, length)) {
    Some(Err(())) => {
      let mut response = text_response(StatusCode::RANGE_NOT_SATISFIABLE, "the range is past the end of the file".to_owned());
      if let Ok(value) = HeaderValue::from_str(&format!("bytes */{length}")) {
        response.headers_mut().insert(header::CONTENT_RANGE, value);
      }
      return response;
    }
    Some(Ok((first, last))) => (StatusCode::PARTIAL_CONTENT, first, last - first + 1, Some((first, last))),
    None => (StatusCode::from_u16(answered.status).unwrap_or(StatusCode::OK), 0, length, None),
  };
  let mut response = Response::new(streamed(file, from, sent));
  *response.status_mut() = status;
  with_headers(&mut response, &kept);
  let headers = response.headers_mut();
  headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
  headers.insert(header::CONTENT_LENGTH, HeaderValue::from(sent));
  if let Some(value) = stretch.and_then(|(first, last)| HeaderValue::from_str(&format!("bytes {first}-{last}/{length}")).ok()) {
    headers.insert(header::CONTENT_RANGE, value);
  }
  response
}

#[cfg(test)]
mod tests {
  use super::asked;

  #[test]
  fn ranges_are_read_as_one_stretch_of_bytes() {
    assert_eq!(asked("bytes=0-9", 100), Some(Ok((0, 9))));
    assert_eq!(asked("bytes=90-", 100), Some(Ok((90, 99))));
    assert_eq!(asked("bytes=-10", 100), Some(Ok((90, 99))));
    assert_eq!(asked("bytes=-500", 100), Some(Ok((0, 99))));
    assert_eq!(asked("bytes=50-500", 100), Some(Ok((50, 99))));
    assert_eq!(asked("bytes=100-", 100), Some(Err(())));
    assert_eq!(asked("bytes=-0", 100), Some(Err(())));
    assert_eq!(asked("bytes=9-0", 100), None);
    assert_eq!(asked("bytes=0-1,4-5", 100), None);
    assert_eq!(asked("items=0-1", 100), None);
    assert_eq!(asked("bytes=-", 100), None);
  }
}
