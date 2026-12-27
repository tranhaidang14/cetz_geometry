//! Native desktop shell for Cetz Geometry.
//!
//! The Trunk-built web application is embedded into the executable at compile
//! time and served from a private `app://` URI scheme, so the resulting binary
//! does not require a local web server or external asset directory.

use std::borrow::Cow;
use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use arboard::{Clipboard, ImageData};
use base64::Engine as _;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{WebView, WebViewBuilder, http::Request, http::Response, http::header::CONTENT_TYPE};

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

const APP_SCHEME: &str = "app";
const APP_URL: &str = "app://localhost/";
const INIT_SCRIPT: &str = r#"
(function () {
  const parseImageDataUrl = (dataUrl) => {
    const comma = dataUrl.indexOf(",");
    if (comma < 0) {
      return null;
    }
    const meta = dataUrl.slice(0, comma);
    if (!meta.startsWith("data:image/") || !meta.endsWith(";base64")) {
      return null;
    }
    return { meta, payload: dataUrl.slice(comma + 1) };
  };

  window.__cetzDesktopSaveFile = (name, content) => {
    if (window.ipc) {
      window.ipc.postMessage("save\n" + name + "\n" + content);
      return true;
    }
    return false;
  };
  window.__cetzDesktopSaveImageFile = (name, dataUrl) => {
    if (!window.ipc) {
      return false;
    }
    const parsed = parseImageDataUrl(dataUrl);
    if (!parsed) {
      return false;
    }
    window.ipc.postMessage(
      "save-image-dialog\n" + name + "\n" + parsed.meta + "\n" + parsed.payload
    );
    return true;
  };
  window.__cetzDesktopCopyImage = (dataUrl) => {
    if (!window.ipc) {
      return false;
    }
    const parsed = parseImageDataUrl(dataUrl);
    if (!parsed) {
      return false;
    }
    window.ipc.postMessage("copy-image\n" + parsed.meta + "\n" + parsed.payload);
    return true;
  };
  window.__cetzDesktopCopyText = (text) => {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.left = "-9999px";
    area.style.top = "0";
    document.body.appendChild(area);
    area.select();
    let copied = false;
    try {
      copied = document.execCommand("copy");
    } catch (_) {
      copied = false;
    }
    area.remove();
    return copied;
  };
})();
"#;

fn mime_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn serve_asset(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let uri_path = request.uri().path();
    let path = if uri_path.is_empty() || uri_path == "/" {
        "/index.html"
    } else {
        uri_path
    };

    if let Some((_, content)) = EMBEDDED_ASSETS.iter().find(|(name, _)| *name == path) {
        return Response::builder()
            .header(CONTENT_TYPE, mime_type(path))
            .header("Cache-Control", "no-store")
            .body(Cow::Borrowed(*content))
            .expect("valid asset response");
    }

    Response::builder()
        .status(404)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Cow::Borrowed(b"Not found" as &[u8]))
        .expect("valid 404 response")
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    let cleaned = cleaned.trim_matches('.');
    if cleaned.is_empty() {
        "cetz-drawing.typ".to_string()
    } else {
        cleaned.to_string()
    }
}

fn save_directory() -> PathBuf {
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let downloads = PathBuf::from(home).join("Downloads");
        return downloads;
    }
    PathBuf::from(".")
}

fn write_download(name: &str, bytes: &[u8]) -> bool {
    let filename = sanitize_filename(name);
    let directory = save_directory();
    if fs::create_dir_all(&directory).is_err() {
        return false;
    }
    fs::write(directory.join(filename), bytes).is_ok()
}

fn parse_image_payload(meta: &str, payload: &str) -> Option<Vec<u8>> {
    if !meta.starts_with("data:image/") || !meta.ends_with(";base64") {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(payload)
        .ok()
}

fn pick_export_directory() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Choose Export Folder");
    let start = save_directory();
    if start.is_dir() {
        dialog = dialog.set_directory(start);
    }
    dialog.pick_folder()
}

fn copy_image_to_clipboard(clipboard: &Rc<RefCell<Option<Clipboard>>>, bytes: &[u8]) -> bool {
    let Ok(decoded) = image::load_from_memory(bytes) else {
        return false;
    };
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let data = ImageData {
        width: width as usize,
        height: height as usize,
        bytes: Cow::Owned(rgba.into_raw()),
    };
    let mut guard = clipboard.borrow_mut();
    if guard.is_none() {
        *guard = Clipboard::new().ok();
    }
    guard
        .as_mut()
        .is_some_and(|clipboard| clipboard.set_image(data).is_ok())
}

fn notify_image_export(webview: &Weak<RefCell<Option<WebView>>>, status: &str) {
    if let Some(slot) = webview.upgrade() {
        if let Some(webview) = slot.borrow().as_ref() {
            let _ = webview.evaluate_script(&format!(
                "window.__cetzImageExportEvent && window.__cetzImageExportEvent({status:?});"
            ));
        }
    }
}

fn handle_ipc(
    request: Request<String>,
    clipboard: &Rc<RefCell<Option<Clipboard>>>,
    webview: &Weak<RefCell<Option<WebView>>>,
) {
    let body = request.body();
    if let Some(rest) = body.strip_prefix("save\n") {
        let Some((name, content)) = rest.split_once('\n') else {
            return;
        };
        let _ = write_download(name, content.as_bytes());
        return;
    }
    if let Some(rest) = body.strip_prefix("save-image-dialog\n") {
        let mut parts = rest.splitn(3, '\n');
        let Some(name) = parts.next() else {
            return;
        };
        let Some(meta) = parts.next() else {
            return;
        };
        let Some(payload) = parts.next() else {
            return;
        };
        let Some(bytes) = parse_image_payload(meta, payload) else {
            notify_image_export(webview, "save-error");
            return;
        };
        let Some(directory) = pick_export_directory() else {
            notify_image_export(webview, "cancelled");
            return;
        };
        let path = directory.join(sanitize_filename(name));
        let status = if fs::write(path, &bytes).is_ok() {
            "saved"
        } else {
            "save-error"
        };
        notify_image_export(webview, status);
        return;
    }
    if let Some(rest) = body.strip_prefix("copy-image\n") {
        let Some((meta, payload)) = rest.split_once('\n') else {
            notify_image_export(webview, "copy-error");
            return;
        };
        let Some(bytes) = parse_image_payload(meta, payload) else {
            notify_image_export(webview, "copy-error");
            return;
        };
        let status = if copy_image_to_clipboard(clipboard, &bytes) {
            "copied"
        } else {
            "copy-error"
        };
        notify_image_export(webview, status);
    }
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Cetz Geometry")
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(720.0, 480.0))
        .build(&event_loop)
        .expect("failed to create application window");

    let clipboard: Rc<RefCell<Option<Clipboard>>> = Rc::new(RefCell::new(None));
    let webview_slot: Rc<RefCell<Option<WebView>>> = Rc::new(RefCell::new(None));
    let ipc_clipboard = clipboard.clone();
    let ipc_webview = Rc::downgrade(&webview_slot);

    let builder = WebViewBuilder::new()
        .with_custom_protocol(APP_SCHEME.into(), |_webview_id, request| {
            serve_asset(request)
        })
        .with_ipc_handler(move |request| {
            handle_ipc(request, &ipc_clipboard, &ipc_webview);
        })
        .with_initialization_script(INIT_SCRIPT)
        .with_url(APP_URL)
        .with_devtools(cfg!(debug_assertions));

    #[cfg(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    ))]
    let webview = builder.build(&window)?;

    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    )))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().expect("window has a default GTK box");
        builder.build_gtk(vbox)?
    };
    *webview_slot.borrow_mut() = Some(webview);

    event_loop.run(move |event, _, control_flow| {
        let _keep_alive = (&webview_slot, &clipboard);
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
}
