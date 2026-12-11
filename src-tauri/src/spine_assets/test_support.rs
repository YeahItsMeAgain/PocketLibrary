use std::collections::VecDeque;
use std::path::Path;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64};

use super::cache::SpineModelPaths;
use super::download::download_pack_with;
use crate::asset_copy;
use crate::packs::{PackStream, PackTransport};

pub(super) const DET_RAW: &[u8] = b"detector fixture\n";
const DET_SHA: &str = "2c30b9eff393b3e029a9266650fe0d1c795188c0526fd3f65859558704b3f2ec";
pub(super) const KEYS_RAW: &[u8] = b"keys fixture\n";
const KEYS_SHA: &str = "8598e9a1e0d013a198e706fee093b3760ccb5a25708d23f8e1f68c556841bc64";
pub(super) const PACK_URL_TEST: &str = "https://example.test/spine-pack.zst";

/// The shipped bundle, scaled down to two tiny files.
pub(super) fn test_entries() -> [(&'static str, u64, &'static str); 2] {
    [
        ("det.onnx", DET_RAW.len() as u64, DET_SHA),
        ("keys.txt", KEYS_RAW.len() as u64, KEYS_SHA),
    ]
}

/// Build a fixture pack: one zstd frame over the concatenated payload
/// files, exactly the shipped format.
pub(super) fn fixture_pack(entries: &[(&str, u64, &str)]) -> (Vec<u8>, String) {
    let mut payload = Vec::new();
    for (name, _, _) in entries {
        let raw = match *name {
            "det.onnx" => DET_RAW,
            "keys.txt" => KEYS_RAW,
            other => panic!("unknown fixture file {other}"),
        };
        payload.extend_from_slice(raw);
    }
    let pack = zstd::encode_all(&payload[..], 19).expect("compress fixture pack");
    let sha = asset_copy::sha256_hex(&pack);
    (pack, sha)
}

pub(super) struct FakeResponse {
    pub(super) status: u16,
    pub(super) chunks: Vec<Result<Vec<u8>, String>>,
}

/// Scripted transport: records every URL and range request, plays back
/// the queued responses in order.
#[derive(Default)]
pub(super) struct FakeTransport {
    responses: Mutex<VecDeque<FakeResponse>>,
    requests: Mutex<Vec<(String, Option<u64>)>>,
}

impl FakeTransport {
    pub(super) fn new(responses: Vec<FakeResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn requests(&self) -> Vec<(String, Option<u64>)> {
        self.requests.lock().expect("requests").clone()
    }

    pub(super) fn ranges(&self) -> Vec<Option<u64>> {
        self.requests()
            .into_iter()
            .map(|(_, range)| range)
            .collect()
    }
}

impl PackTransport for FakeTransport {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>
    {
        self.requests
            .lock()
            .expect("requests")
            .push((url.to_owned(), range_from));
        let response = self
            .responses
            .lock()
            .expect("responses")
            .pop_front()
            .expect("fake transport ran out of scripted responses");
        Box::pin(async move {
            let stream: PackStream = Box::pin(futures_util::stream::iter(response.chunks));
            Ok((response.status, stream))
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_download(
    transport: &FakeTransport,
    app_data_dir: &Path,
    entries: &[(&str, u64, &str)],
    pack_bytes: u64,
    pack_sha256: &str,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<SpineModelPaths, String> {
    tauri::async_runtime::block_on(download_pack_with(
        transport,
        app_data_dir,
        entries,
        pack_bytes,
        pack_sha256,
        PACK_URL_TEST,
        available,
        cancel,
        progress,
    ))
}

pub(super) fn whole(bytes: &[u8]) -> FakeResponse {
    FakeResponse {
        status: 200,
        chunks: vec![Ok(bytes.to_vec())],
    }
}
