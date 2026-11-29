//! Content identity for library files.
//!
//! The canonical key is a BLAKE3 hash of the complete file. It survives a
//! rename, a move and a fresh SAF tree grant, where paths and document URIs do
//! not. A smaller head/tail "quick key" gives rescans a cheap pre-filter; it is
//! never used as the identity because equal-length files with identical front
//! and back matter can collide.

/// Bytes taken from the head and from the tail when building a quick key.
pub const QUICK_SPAN: usize = 64 * 1024;

/// The full, canonical content hash of a file, as lowercase hex.
pub fn content_hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// A cheap fingerprint of a file's length plus its head and tail.
///
/// Files shorter than two spans are hashed whole. The length is mixed in so a
/// truncated copy cannot share a key with its original.
pub fn quick_key(bytes: &[u8]) -> String {
    if bytes.len() <= QUICK_SPAN * 2 {
        quick_key_from_parts(bytes.len() as u64, bytes, &[])
    } else {
        quick_key_from_parts(
            bytes.len() as u64,
            &bytes[..QUICK_SPAN],
            &bytes[bytes.len() - QUICK_SPAN..],
        )
    }
}

/// Build a quick key from a source that read only the head and tail.
///
/// `length` is the complete file length; `head` and `tail` are the first and
/// last [`QUICK_SPAN`] bytes. For files no longer than two spans, `head` holds
/// the whole file and `tail` is empty.
pub fn quick_key_from_parts(length: u64, head: &[u8], tail: &[u8]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&length.to_le_bytes());
    hasher.update(head);
    hasher.update(tail);
    hasher.finalize().to_hex().to_string()
}

/// The identity of an ordered set of files, such as a folder of chapter MP3s.
///
/// `files` must already be in listening order. Each entry is the file's full
/// content hash and its size in bytes, so moving the folder or renaming the
/// files cannot change the identity while their contents and order stay the
/// same. The set is not a hash of hashes: sizes are mixed in and the sequence
/// is length-prefixed, so two different partitions cannot share an identity.
pub fn set_content_hash(files: &[(String, u64)]) -> String {
    ordered_fingerprint("pocketlibrary.set.v1", files)
}

/// A cheap fingerprint of an ordered set, built from head-and-tail quick keys.
pub fn set_quick_key(files: &[(String, u64)]) -> String {
    ordered_fingerprint("pocketlibrary.set-quick.v1", files)
}

fn ordered_fingerprint(domain: &str, files: &[(String, u64)]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain.as_bytes());
    hasher.update(&(files.len() as u64).to_le_bytes());
    for (fingerprint, size) in files {
        hasher.update(&size.to_le_bytes());
        hasher.update(&(fingerprint.len() as u64).to_le_bytes());
        hasher.update(fingerprint.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_key_is_stable_and_tracks_the_tail() {
        let mut bytes = vec![7u8; QUICK_SPAN * 3];
        let first = quick_key(&bytes);
        assert_eq!(first, quick_key(&bytes), "the same bytes give the same key");

        let last = bytes.len() - 1;
        bytes[last] = 9;
        assert_ne!(
            first,
            quick_key(&bytes),
            "a change in the tail is visible to the quick key"
        );
    }

    #[test]
    fn quick_key_mixes_in_length() {
        let short = vec![1u8; 32];
        let mut long = short.clone();
        long.push(0);
        assert_ne!(quick_key(&short), quick_key(&long));
    }

    #[test]
    fn parts_build_the_same_key_as_whole_bytes() {
        let bytes = vec![3u8; QUICK_SPAN * 3];
        assert_eq!(
            quick_key(&bytes),
            quick_key_from_parts(
                bytes.len() as u64,
                &bytes[..QUICK_SPAN],
                &bytes[bytes.len() - QUICK_SPAN..],
            )
        );
    }

    #[test]
    fn identical_bytes_have_the_same_full_hash() {
        assert_eq!(content_hash(b"same"), content_hash(b"same"));
        assert_ne!(content_hash(b"same"), content_hash(b"other"));
    }

    #[test]
    fn a_set_hash_cares_about_order_and_membership_not_names() {
        let first = ("a".repeat(64), 100);
        let second = ("b".repeat(64), 200);
        let ordered = vec![first.clone(), second.clone()];
        let reversed = vec![second.clone(), first.clone()];

        assert_eq!(
            set_content_hash(&ordered),
            set_content_hash(&ordered),
            "the same ordered files give the same identity"
        );
        assert_ne!(
            set_content_hash(&ordered),
            set_content_hash(&reversed),
            "listening order is part of identity"
        );
        assert_ne!(
            set_content_hash(&ordered),
            set_content_hash(std::slice::from_ref(&first)),
            "a removed chapter changes identity"
        );
        assert_ne!(
            set_content_hash(&ordered),
            set_content_hash(&[(first.0, first.1 + 1), second]),
            "size is mixed into identity"
        );
    }

    #[test]
    fn set_and_quick_identities_use_separate_domains() {
        let files = vec![("a".repeat(64), 100)];
        assert_ne!(set_content_hash(&files), set_quick_key(&files));
    }
}
