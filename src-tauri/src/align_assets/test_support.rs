use std::collections::VecDeque;
use std::path::Path;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64};

use super::bundle::BundleFile;
use super::cache::AlignModelPaths;
use super::download::download_pack_with;
use crate::asset_copy;
use crate::packs::{PackStream, PackTransport};

/// `zstd -19` of [`MODEL_RAW`]; the installed form is what is verified.
pub(super) const MODEL_RAW: &[u8] = b"alignment model fixture\n";
pub(super) const MODEL_PACKED: &[u8] = &[
    0x28, 0xb5, 0x2f, 0xfd, 0x24, 0x18, 0xc1, 0x00, 0x00, 0x61, 0x6c, 0x69, 0x67, 0x6e, 0x6d, 0x65,
    0x6e, 0x74, 0x20, 0x6d, 0x6f, 0x64, 0x65, 0x6c, 0x20, 0x66, 0x69, 0x78, 0x74, 0x75, 0x72, 0x65,
    0x0a, 0x61, 0x79, 0x2b, 0x36,
];
const MODEL_SHA: &str = "dce242a0e301f379c71daa967eec9c562148f04e82c869fd00a2c79b66b45b12";
const MODEL_PACKED_SHA: &str = "57075575abd1d4d195994871bf2e96aebd6e3850fc33976fd4664966c59c09e4";
pub(super) const VOCAB: &[u8] = b"vocab fixture\n";
const VOCAB_SHA: &str = "30f7608e49f591748540324d8cf090f7d1e8395a48335b2279038ceead6f26b5";
pub(super) const PACK_URL_TEST: &str = "https://example.test/align-pack.zst";

/// The shipped bundle, scaled down to two tiny files.
pub(super) fn test_bundle() -> [BundleFile; 2] {
    [
        BundleFile {
            payload: "model.onnx.zst",
            local: "model.onnx",
            bytes: MODEL_RAW.len() as u64,
            sha256: MODEL_SHA,
            packed: Some((MODEL_PACKED.len() as u64, MODEL_PACKED_SHA)),
        },
        BundleFile {
            payload: "vocab.json",
            local: "vocab.json",
            bytes: VOCAB.len() as u64,
            sha256: VOCAB_SHA,
            packed: None,
        },
    ]
}

/// Build a fixture pack: one zstd frame over the concatenated payload
/// files, exactly the shipped format. Returns the pack bytes and its
/// SHA-256 (the pin a test serves it under).
pub(super) fn fixture_pack(model_payload: &[u8], vocab: &[u8]) -> (Vec<u8>, String) {
    let mut payload = model_payload.to_vec();
    payload.extend_from_slice(vocab);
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
    files: &[BundleFile],
    pack_bytes: u64,
    pack_sha256: &str,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    tauri::async_runtime::block_on(download_pack_with(
        transport,
        app_data_dir,
        files,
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
