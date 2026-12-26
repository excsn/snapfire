//! The system's share sheet for files on disk, shown from the window.

use std::path::PathBuf;

/// The files and folders of `paths` the share sheet is handed. An empty list is refused and so is a path that does not exist.
pub fn shareable(paths: &[String]) -> Result<Vec<PathBuf>, String> {
  if paths.is_empty() {
    return Err("desktop.share needs paths, a list of strings".to_owned());
  }
  paths
    .iter()
    .map(|path| match PathBuf::from(path) {
      path if path.exists() => Ok(path),
      path => Err(format!("desktop.share: `{}` does not exist", path.display())),
    })
    .collect()
}

/// Shows the share sheet for `paths` over `webview`, at the pointer when it is over the page and under the top of the page otherwise. `done` hears whether the user chose a service, once, on this thread. Runs on the main thread.
#[cfg(target_os = "macos")]
pub(crate) fn show(webview: &wry::WebView, paths: &[String], done: impl FnOnce(bool) + 'static) -> Result<(), String> {
  use objc2::rc::Retained;
  use objc2::runtime::{AnyObject, ProtocolObject};
  use objc2::{AnyThread, MainThreadMarker};
  use objc2_app_kit::NSSharingServicePicker;
  use objc2_foundation::{NSArray, NSRectEdge, NSString, NSURL};
  use wry::WebViewExtMacOS;

  let files = shareable(paths)?;
  let main = MainThreadMarker::new().ok_or("desktop.share runs on the window's thread")?;
  let urls: Vec<Retained<AnyObject>> = files.iter().map(|file| Retained::into_super(Retained::into_super(NSURL::fileURLWithPath(&NSString::from_str(&file.display().to_string()))))).collect();
  // SAFETY: the items are file URLs, which the picker takes.
  let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &NSArray::from_retained_slice(&urls)) };
  let choice = macos::Choice::new(main, Box::new(done));
  picker.setDelegate(Some(ProtocolObject::from_ref(&*choice)));
  let web = webview.webview();
  let at = macos::anchor(&web);
  if let Some((_, earlier)) = macos::SHOWN.with(|shown| shown.replace(Some((picker.clone(), choice)))) {
    earlier.settle(false);
  }
  picker.showRelativeToRect_ofView_preferredEdge(at, &web, NSRectEdge::MinY);
  Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn show(_webview: &wry::WebView, _paths: &[String], _done: impl FnOnce(bool) + 'static) -> Result<(), String> {
  Err("desktop: share is macOS's for now".to_owned())
}

#[cfg(target_os = "macos")]
mod macos {
  use std::cell::RefCell;

  use objc2::rc::Retained;
  use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
  use objc2_app_kit::{NSSharingService, NSSharingServicePicker, NSSharingServicePickerDelegate, NSView};
  use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};

  thread_local! {
    /// The picker last shown with its delegate. The picker holds its delegate weakly, so both are kept until the next one replaces them.
    pub(super) static SHOWN: RefCell<Option<(Retained<NSSharingServicePicker>, Retained<Choice>)>> = const { RefCell::new(None) };
  }

  pub(super) struct Asked {
    done: RefCell<Option<Box<dyn FnOnce(bool)>>>,
  }

  define_class!(
    // SAFETY: NSObject may be subclassed freely and the class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FSRShareChoice"]
    #[ivars = Asked]
    pub(super) struct Choice;

    unsafe impl NSObjectProtocol for Choice {}

    unsafe impl NSSharingServicePickerDelegate for Choice {
      #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
      fn chose(&self, _picker: &NSSharingServicePicker, service: Option<&NSSharingService>) {
        self.settle(service.is_some());
      }
    }
  );

  impl Choice {
    pub(super) fn new(main: MainThreadMarker, done: Box<dyn FnOnce(bool)>) -> Retained<Self> {
      let this = Self::alloc(main).set_ivars(Asked { done: RefCell::new(Some(done)) });
      // SAFETY: NSObject's init takes no argument and answers the object.
      unsafe { msg_send![super(this), init] }
    }

    pub(super) fn settle(&self, chosen: bool) {
      let done = self.ivars().done.borrow_mut().take();
      if let Some(done) = done {
        done(chosen);
      }
    }
  }

  /// A point of `view` to show the picker at: the pointer when it is over the view, else the middle of the view's top edge.
  pub(super) fn anchor(view: &NSView) -> NSRect {
    let bounds = view.bounds();
    let over = |point: &NSPoint| (bounds.origin.x..=bounds.origin.x + bounds.size.width).contains(&point.x) && (bounds.origin.y..=bounds.origin.y + bounds.size.height).contains(&point.y);
    let top = if view.isFlipped() { bounds.origin.y } else { bounds.origin.y + bounds.size.height };
    let pointer = view.window().map(|window| view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None)).filter(over);
    NSRect::new(pointer.unwrap_or(NSPoint::new(bounds.origin.x + bounds.size.width / 2.0, top)), NSSize::new(1.0, 1.0))
  }
}
