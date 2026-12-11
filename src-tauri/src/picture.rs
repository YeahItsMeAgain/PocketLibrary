//! Decoding a reader-chosen photo for the Edit picture page.
//!
//! The page first tries the WebView's own decoders, but a WebView `<img>`
//! refuses HEIC/HEIF photos on many Android builds — the gallery's default
//! format on plenty of phones — so the chosen bytes come to the shell as a
//! last resort. On Android the Kotlin `PicturePlugin` decodes with the
//! platform decoders (which accept every format the gallery holds, EXIF
//! orientation applied) and answers the same bounded JPEG data URL the
//! WebView paths produce. Everywhere else the `image` crate is the fallback.
//! Either way the answer is `data:image/jpeg;base64,...` with the longest
//! edge at most `max_edge`, or `None` when nothing could read the bytes.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;

const DEFAULT_MAX_EDGE: u32 = 640;
const MAX_EDGE_LIMIT: u32 = 4096;

/// Decode `data_base64` (a whole photo file) to a bounded JPEG data URL.
#[tauri::command]
pub async fn decode_picture_image(
    app: tauri::AppHandle,
    data_base64: String,
    max_edge: Option<u32>,
) -> Result<Option<String>, String> {
    let max_edge = max_edge
        .unwrap_or(DEFAULT_MAX_EDGE)
        .clamp(1, MAX_EDGE_LIMIT);

    #[cfg(target_os = "android")]
    if let Some(decoded) = decode_on_android(&app, &data_base64, max_edge).await {
        return Ok(Some(decoded));
    }
    #[cfg(not(target_os = "android"))]
    let _ = &app;

    let bytes = STANDARD
        .decode(data_base64.as_bytes())
        .map_err(|_| "That picture could not be read.".to_owned())?;
    Ok(decode_with_image_crate(&bytes, max_edge))
}

/// The Kotlin bridge's answer: the bounded JPEG data URL, when it decoded.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DecodedPicture {
    data_url: Option<String>,
}

#[cfg(target_os = "android")]
async fn decode_on_android(
    app: &tauri::AppHandle,
    data_base64: &str,
    max_edge: u32,
) -> Option<String> {
    use tauri::Manager;

    let decoder = app
        .try_state::<android::AndroidPictureDecoder<tauri::Wry>>()?
        .0
        .clone();
    let decoded: DecodedPicture = decoder
        .run_mobile_plugin_async(
            "decodePicture",
            serde_json::json!({ "dataBase64": data_base64, "maxEdge": max_edge }),
        )
        .await
        .ok()?;
    decoded.data_url
}

/// Decode with the `image` crate and bound the longest edge. Used off
/// Android, and as the second chance on Android when the platform decoder
/// refused (a format the crate reads but `ImageDecoder` does not). The
/// crate does not apply EXIF orientation; off Android the WebView paths
/// ahead of this one already handled oriented photos, so this path only
/// ever sees files they refused.
fn decode_with_image_crate(bytes: &[u8], max_edge: u32) -> Option<String> {
    use std::io::Cursor;

    use image::ImageReader;

    let image = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let bounded = image.thumbnail(max_edge, max_edge);
    let mut encoded: Vec<u8> = Vec::new();
    bounded
        .write_to(&mut Cursor::new(&mut encoded), image::ImageFormat::Jpeg)
        .ok()?;
    Some(format!(
        "data:image/jpeg;base64,{}",
        STANDARD.encode(&encoded)
    ))
}

#[cfg(target_os = "android")]
mod android {
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{Manager, Runtime};

    /// The registered Kotlin bridge. Kept in app state so commands can call it.
    pub struct AndroidPictureDecoder<R: Runtime>(pub PluginHandle<R>);

    pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
        Builder::<R, ()>::new("pocketlibrary-picture")
            .setup(|app, api| {
                let handle = api.register_android_plugin("app.pocketlibrary", "PicturePlugin")?;
                app.manage(AndroidPictureDecoder(handle));
                Ok(())
            })
            .build()
    }
}

#[cfg(target_os = "android")]
pub use android::plugin as android_plugin;

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        use std::io::Cursor;

        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 90, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("encode the test PNG");
        bytes
    }

    #[test]
    fn the_image_crate_path_bounds_a_png_to_a_jpeg_data_url() {
        let decoded =
            decode_with_image_crate(&png_bytes(100, 50), 40).expect("a PNG decodes to a data URL");
        let encoded = decoded
            .strip_prefix("data:image/jpeg;base64,")
            .expect("the answer is a JPEG data URL");
        let bytes = STANDARD.decode(encoded).expect("the payload is base64");
        let back = image::load_from_memory(&bytes).expect("the payload is a JPEG");
        assert_eq!(back.width(), 40);
        assert_eq!(back.height(), 20);
    }

    #[test]
    fn undecodable_bytes_come_back_none() {
        assert!(decode_with_image_crate(b"not a picture", 640).is_none());
        assert!(decode_with_image_crate(&[], 640).is_none());
    }
}
