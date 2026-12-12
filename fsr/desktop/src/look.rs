//! Pictures the window's page for `snapfire_fsr_host::window::look`, on the window's own thread.

use snapfire_fsr_host::window::Reply;

/// Takes the page as the window shows it and what `script` answers in it, handing both to `reply` once both are in.
#[cfg(target_os = "macos")]
pub(crate) fn take(webview: &wry::WebView, shown: &tao::window::Window, script: Option<String>, reply: Reply) {
  use std::cell::RefCell;
  use std::rc::Rc;

  use block2::RcBlock;
  use objc2::runtime::AnyObject;
  use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
  use objc2_foundation::{NSDictionary, NSError, NSString};
  use snapfire_fsr_host::window::Look;
  use wry::WebViewExtMacOS;

  if shown.is_minimized() || !shown.is_visible() {
    reply(Err("the window is minimised or hidden, so none of it is on screen".into()));
    return;
  }
  let web = webview.webview();
  let frame = web.frame();

  struct Gathered {
    picture: Option<Result<Vec<u8>, String>>,
    page: Option<String>,
    reply: Option<Reply>,
    size: (f64, f64),
  }
  let gathered = Rc::new(RefCell::new(Gathered { picture: None, page: script.is_none().then(String::new), reply: Some(reply), size: (frame.size.width, frame.size.height) }));
  let finish = |gathered: &Rc<RefCell<Gathered>>| {
    let mut held = gathered.borrow_mut();
    if held.picture.is_none() || held.page.is_none() {
      return;
    }
    let (Some(picture), Some(page), Some(reply)) = (held.picture.take(), held.page.take(), held.reply.take()) else { return };
    let (width, height) = held.size;
    drop(held);
    reply(picture.map(|picture| Look { picture, width, height, page }));
  };

  if let Some(script) = script {
    let paged = gathered.clone();
    let named = RcBlock::new(move |value: *mut AnyObject, _error: *mut NSError| {
      // SAFETY: WebKit hands the script's value or null, valid for the length of the call.
      let text = unsafe { value.as_ref() }.and_then(|value| value.downcast_ref::<NSString>()).map(NSString::to_string).unwrap_or_default();
      paged.borrow_mut().page = Some(text);
      finish(&paged);
    });
    // SAFETY: the handler runs once, on this thread.
    unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str(&script), Some(&named)) };
  }
  let pictured = gathered.clone();
  let done = RcBlock::new(move |picture: *mut NSImage, error: *mut NSError| {
    // SAFETY: WebKit hands the picture or the error, each null or valid for the length of the call.
    let (picture, error) = unsafe { (picture.as_ref(), error.as_ref()) };
    let png = match (picture, error) {
      (Some(picture), _) => picture
        .TIFFRepresentation()
        .and_then(|tiff| NSBitmapImageRep::imageRepWithData(&tiff))
        // SAFETY: an empty dictionary holds no property of the wrong type.
        .and_then(|bitmap| unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) })
        .map(|data| data.to_vec())
        .ok_or_else(|| "the window's picture has no pixels".to_owned()),
      (None, Some(error)) => Err(format!("the window could not be pictured: {}", error.localizedDescription())),
      (None, None) => Err("the window could not be pictured".to_owned()),
    };
    pictured.borrow_mut().picture = Some(png);
    finish(&pictured);
  });
  // SAFETY: no configuration takes the visible page at the window's size; the handler runs once, on this thread.
  unsafe { web.takeSnapshotWithConfiguration_completionHandler(None, &done) };
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn take(_webview: &wry::WebView, _shown: &tao::window::Window, _script: Option<String>, reply: Reply) {
  reply(Err("looking at the window is only possible on macOS".into()));
}
