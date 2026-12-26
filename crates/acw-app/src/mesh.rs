//! The `mesh://` scheme (AD-05; architecture, "UI architecture"). The UI
//! loads a body's mesh as a binary buffer from `mesh://localhost/<handle>`,
//! or `http://mesh.localhost/<handle>` on Windows, never through JSON. The
//! core serves the file straight from the open project's `.cache/mesh/`.
//!
//! A handle is the SHA-256 of the file's bytes, so the answer never changes
//! and may be kept for good. Only a handle of 64 hex digits is looked up,
//! and only in the open project's cache, so the scheme reads no other file. An
//! image that a blueprint shows comes the same way from `references/`, by the
//! SHA-256 of its bytes too.

use std::io::Read;
use std::path::{Path, PathBuf};

use acw_core::reference::Format;
use acw_store::layout;
use tauri::http::{HeaderValue, Response, StatusCode, header};

/// The scheme's name, as the UI's URLs and the content security policy
/// spell it.
pub const SCHEME: &str = "mesh";

/// The largest mesh file served. A body of a million triangles, the whole
/// view NF-01 asks for, takes about 100 MB; a bigger file is not one the
/// viewport could draw.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// The file of the mesh `handle` in the cache of the project at `project`.
pub fn file(project: &Path, handle: &str) -> PathBuf {
    layout::mesh_dir(project).join(format!("{handle}.bin"))
}

/// What the scheme answers a request for `path`, the URL's path such as
/// `/<handle>`, while `project` is the open project's folder. An image of a
/// blueprint is `/image/<file>`, with the name `references.lock` gives it
/// (F-700).
pub fn serve(project: Option<&Path>, path: &str) -> (StatusCode, Vec<u8>) {
    match path.strip_prefix("/image/") {
        Some(file) => image(project, file),
        None => serve_up_to(project, path, MAX_BYTES),
    }
}

/// The image `file` that the project brought in, or that waits for it: a
/// name of 64 hex digits and an image's extension, and no other file. The
/// window reads it as a picture, whatever the bytes say they are.
fn image(project: Option<&Path>, file: &str) -> (StatusCode, Vec<u8>) {
    if !Format::of(file).is_some_and(Format::is_image) {
        return (StatusCode::BAD_REQUEST, b"not an image's name".to_vec());
    }
    let Some(project) = project else {
        return (StatusCode::NOT_FOUND, b"no project is open".to_vec());
    };
    match acw_store::references::read(project, file) {
        Ok(Some(bytes)) => (StatusCode::OK, unturned(bytes)),
        _ => (StatusCode::NOT_FOUND, b"no such image".to_vec()),
    }
}

/// A PNG without what its EXIF data say of how it is turned, and any other
/// file as it is. WebView2 turns such a PNG and WebKit does not, and the two
/// points of a blueprint are pixels as they lie in the file.
fn unturned(mut png: Vec<u8>) -> Vec<u8> {
    const HEAD: usize = 8;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png;
    }
    let mut at = HEAD;
    // A chunk: its length, its name, its data and a checksum.
    while let Some(&[a, b, c, d, ref name @ ..]) = png.get(at..at + 8) {
        let after = usize::try_from(u32::from_be_bytes([a, b, c, d]))
            .ok()
            .and_then(|length| at.checked_add(12)?.checked_add(length))
            .filter(|after| *after <= png.len());
        let Some(after) = after else { break };
        if name == b"eXIf" {
            png.drain(at..after);
        } else {
            at = after;
        }
    }
    png
}

/// As [`serve`], for files up to `max` bytes.
fn serve_up_to(project: Option<&Path>, path: &str, max: u64) -> (StatusCode, Vec<u8>) {
    let handle = path.strip_prefix('/').unwrap_or(path);
    if !is_handle(handle) {
        return (StatusCode::BAD_REQUEST, b"not a mesh handle".to_vec());
    }
    let Some(project) = project else {
        return (StatusCode::NOT_FOUND, b"no project is open".to_vec());
    };
    let Ok(opened) = std::fs::File::open(file(project, handle)) else {
        return (StatusCode::NOT_FOUND, b"no such mesh".to_vec());
    };
    let mut bytes = Vec::new();
    // One byte more than the limit tells a file that is too big.
    match opened.take(max + 1).read_to_end(&mut bytes) {
        Ok(_) if bytes.len() as u64 > max => (
            StatusCode::PAYLOAD_TOO_LARGE,
            b"the mesh is too big to draw".to_vec(),
        ),
        Ok(_) => (StatusCode::OK, bytes),
        Err(_) => (StatusCode::NOT_FOUND, b"no such mesh".to_vec()),
    }
}

/// Whether `text` is a handle: 64 lowercase hex digits.
pub fn is_handle(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The origin of the app's own page, the only page that may read a mesh
/// (F-810), as Tauri works it out for its own schemes: the dev server's
/// origin `dev` in a dev build, else `tauri://localhost`, or
/// `http://tauri.localhost` on Windows (`https` when the app uses it).
pub fn page_origin(dev: Option<&str>, https: bool, dev_build: bool) -> String {
    match dev {
        Some(dev) if dev_build => dev.to_string(),
        _ if cfg!(windows) => format!("{}://tauri.localhost", if https { "https" } else { "http" }),
        _ => "tauri://localhost".to_string(),
    }
}

/// The HTTP response for [`serve`]'s answer, which only the page at
/// `origin` may read (see [`page_origin`]). The scheme is another origin
/// than the app's page, so the reply names the page's. A mesh may be kept
/// for good: its name is its content.
pub fn response((status, body): (StatusCode, Vec<u8>), origin: &str) -> Response<Vec<u8>> {
    let mut builder = Response::builder().status(status);
    if let Ok(value) = HeaderValue::from_str(origin) {
        builder = builder.header(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    builder = if status == StatusCode::OK {
        builder
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
    } else {
        builder.header(header::CONTENT_TYPE, "text/plain")
    };
    builder
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HANDLE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_mesh_is_served_from_the_open_project_s_cache() {
        let dir = tempfile::tempdir().unwrap();
        let folder = layout::mesh_dir(dir.path());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{HANDLE}.bin")), b"ACWM....").unwrap();
        let (status, body) = serve(Some(dir.path()), &format!("/{HANDLE}"));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"ACWM....");
        let reply = response((status, body), "tauri://localhost");
        assert_eq!(
            reply.headers()[header::CONTENT_TYPE],
            "application/octet-stream"
        );
        assert!(
            reply.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
    }

    #[test]
    fn only_a_handle_in_the_open_project_is_looked_up() {
        let dir = tempfile::tempdir().unwrap();
        // A file next to the cache is out of reach, whatever the path.
        std::fs::write(dir.path().join("project.toml"), b"secret").unwrap();
        for path in [
            "/../../project.toml",
            "/project.toml",
            "/%2e%2e%2fproject.toml",
            &format!("/{}", HANDLE.to_uppercase()),
            &format!("/{HANDLE}.bin"),
            &format!("/{HANDLE}/x"),
            "/",
            "",
        ] {
            assert_eq!(
                serve(Some(dir.path()), path).0,
                StatusCode::BAD_REQUEST,
                "{path}"
            );
        }
        // A handle the cache does not hold, or no project at all.
        assert_eq!(
            serve(Some(dir.path()), &format!("/{HANDLE}")).0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(serve(None, &format!("/{HANDLE}")).0, StatusCode::NOT_FOUND);
        let reply = response(serve(None, "/x"), "tauri://localhost");
        assert_eq!(reply.headers()[header::CONTENT_TYPE], "text/plain");
    }

    #[test]
    fn a_mesh_too_big_to_draw_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(layout::mesh_dir(dir.path())).unwrap();
        std::fs::write(file(dir.path(), HANDLE), [0u8; 65]).unwrap();
        let path = format!("/{HANDLE}");
        let (status, body) = serve_up_to(Some(dir.path()), &path, 64);
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body.len() < 100);
        assert_eq!(serve_up_to(Some(dir.path()), &path, 65).0, StatusCode::OK);
    }

    #[test]
    fn only_the_app_s_own_page_may_read_a_mesh() {
        let dev = Some("http://localhost:5173");
        assert_eq!(page_origin(dev, false, true), "http://localhost:5173");
        let app = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        // A build that serves its own page never names the dev server.
        assert_eq!(page_origin(dev, false, false), app);
        assert_eq!(page_origin(None, false, true), app);
        if cfg!(windows) {
            assert_eq!(page_origin(None, true, false), "https://tauri.localhost");
        }
        let reply = response((StatusCode::OK, b"ACWM".to_vec()), app);
        assert_eq!(reply.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], app);
        let refused = response((StatusCode::NOT_FOUND, Vec::new()), app);
        assert_eq!(refused.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], app);
    }

    #[test]
    fn a_png_is_shown_as_its_pixels_lie() {
        let chunk = |name: &[u8; 4], data: &[u8]| {
            let length = u32::try_from(data.len()).unwrap().to_be_bytes();
            [&length, name.as_slice(), data, b"csum"].concat()
        };
        let head = b"\x89PNG\r\n\x1a\n".as_slice();
        let (size, turn) = (chunk(b"IHDR", &[7; 13]), chunk(b"eXIf", b"MM\0*turned"));
        let (pixels, end) = (chunk(b"IDAT", b"eXIf"), chunk(b"IEND", b""));
        let plain = [head, &size, &pixels, &end].concat();
        let turned = [head, &size, &turn, &pixels, &turn, &end].concat();
        assert_eq!(unturned(turned.clone()), plain);
        assert_eq!(unturned(plain.clone()), plain);
        // A broken one and another format stay as they are.
        for cut in 0..turned.len() {
            let _ = unturned(turned[..cut].to_vec());
        }
        let broken = [head, &[0xff; 20]].concat();
        assert_eq!(unturned(broken.clone()), broken);
        assert_eq!(unturned(turn.clone()), turn);
        // The project's file is not touched: its name is its content.
        let dir = tempfile::tempdir().unwrap();
        let file = acw_store::references::stage(dir.path(), Format::Png, &turned).unwrap();
        assert_eq!(serve(Some(dir.path()), &format!("/image/{file}")).1, plain);
        let kept = acw_store::references::read(dir.path(), &file).unwrap();
        assert_eq!(kept.unwrap(), turned);
    }

    #[test]
    fn a_blueprint_s_image_is_served_by_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"\x89PNG\r\n\x1a\nan image";
        let file = acw_store::references::stage(dir.path(), Format::Png, bytes).unwrap();
        // Before it is the project's, and after.
        for _ in 0..2 {
            let (status, body) = serve(Some(dir.path()), &format!("/image/{file}"));
            assert_eq!(
                (status, body.as_slice()),
                (StatusCode::OK, bytes.as_slice())
            );
            acw_store::references::keep(dir.path(), &file).unwrap();
        }
        let model = acw_store::references::stage(dir.path(), Format::Stl, b"solid").unwrap();
        for (path, status) in [
            (format!("/image/{model}"), StatusCode::BAD_REQUEST),
            (format!("/image/../{file}"), StatusCode::BAD_REQUEST),
            (format!("/{file}"), StatusCode::BAD_REQUEST),
            (format!("/image/{HANDLE}.png"), StatusCode::NOT_FOUND),
        ] {
            assert_eq!(serve(Some(dir.path()), &path).0, status, "{path}");
        }
        assert_eq!(
            serve(None, &format!("/image/{file}")).0,
            StatusCode::NOT_FOUND
        );
    }
}
