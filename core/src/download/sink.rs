//! The landing seam: where validated bytes become a file in the library.
//!
//! Android implements it on SAF and the tests use in-memory fakes. Two entry
//! points exist because a book can be too large to hold: [`DownloadSink::write_file`]
//! takes bytes already in memory (covers, small EPUBs), and
//! [`DownloadSink::write_file_from_path`] copies a local staged file in bounded
//! chunks, which is the only way a gigabyte narration lands on a phone.

use std::fs;
use std::path::Path;

use crate::error::{Error, Result};

/// Bytes read from a staged file per write on the streaming copy path.
///
/// One megabyte keeps a 900 MB narration moving through a phone's SAF provider
/// without a buffer that matters, and makes any fake sink see more than one
/// write for a real book.
pub const COPY_CHUNK: usize = 1024 * 1024;

/// Where validated book bytes can be written, and where the layout migration
/// can list, create and move files. Implemented by the Android SAF adapter;
/// tests use fakes that can fail or pre-seed collisions.
pub trait DownloadSink: Send + Sync {
    /// Names already in the library folder root, for collision numbering.
    fn list_root(&self) -> Result<Vec<String>>;

    /// Write one complete, validated file. Implementations should use a
    /// temporary name and rename when their provider supports it.
    fn write_file(&self, name: &str, bytes: &[u8]) -> Result<()>;

    /// Copy one local staged file into the library.
    ///
    /// A narration can be larger than the device has memory for, so a sink must
    /// read the source in bounded chunks and write them as it goes instead of
    /// taking a whole-file slice. The temporary name → rename rule of
    /// [`DownloadSink::write_file`] still applies: a crash may leave a staging
    /// copy behind, never a half-written book under its real name.
    fn write_file_from_path(&self, name: &str, source: &Path) -> Result<()>;

    /// Write and return the path the provider actually created.
    ///
    /// A provider may sanitise a component or add a collision suffix. The
    /// default keeps the old whole-file contract for in-memory fakes; the SAF
    /// sink overrides it with the real path.
    fn write_file_at(&self, name: &str, bytes: &[u8]) -> Result<String> {
        self.write_file(name, bytes)?;
        Ok(name.to_owned())
    }

    /// Copy and return the path the provider actually created.
    fn write_file_from_path_at(&self, name: &str, source: &Path) -> Result<String> {
        self.write_file_from_path(name, source)?;
        Ok(name.to_owned())
    }

    /// Immediate child names of a library-relative directory. `""` is the
    /// root. A missing directory reads as empty so collision checks stay cheap.
    fn list_dir(&self, dir: &str) -> Result<Vec<String>> {
        if dir.is_empty() {
            self.list_root()
        } else {
            Ok(Vec::new())
        }
    }

    /// Create a directory and its parents. A path that already exists is fine.
    fn create_dir(&self, _dir: &str) -> Result<()> {
        Ok(())
    }

    /// Move one file, returning the path it actually landed at.
    ///
    /// A provider that refuses must leave the source in place and return an
    /// error; the caller then leaves the catalog record untouched.
    fn move_file(&self, from: &str, to: &str) -> Result<String> {
        let _ = (from, to);
        Err(Error::LibraryFile {
            message: "this file store cannot move files".to_owned(),
        })
    }

    /// Whether a library-relative file or directory exists.
    fn exists(&self, _path: &str) -> Result<bool> {
        Ok(false)
    }

    /// Remove a directory only when it is empty. A non-empty directory is left
    /// alone; this is used to clear a folder a narration has just left.
    fn remove_empty_dir(&self, _dir: &str) -> Result<()> {
        Ok(())
    }
}

/// Read `source` in [`COPY_CHUNK`] slices and hand each one to `write`.
///
/// Sinks that keep their destination in memory use this so the streaming path
/// is exercised offline with the same chunking a device performs. The real SAF
/// sink has its own loop because each chunk is a provider write.
pub fn copy_in_chunks(source: &Path, mut write: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut file = fs::File::open(source).map_err(|error| Error::DownloadDisk {
        message: error.to_string(),
    })?;
    let mut buffer = vec![0u8; COPY_CHUNK];
    loop {
        let read =
            std::io::Read::read(&mut file, &mut buffer).map_err(|error| Error::DownloadDisk {
                message: error.to_string(),
            })?;
        if read == 0 {
            return Ok(());
        }
        write(&buffer[..read])?;
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{COPY_CHUNK, DownloadSink, copy_in_chunks};
    use crate::error::Result;

    /// The shape every in-memory sink uses: chunked reads, no whole-file slice,
    /// and a record of how many writes the copy made.
    struct ChunkRecorder {
        sizes: std::sync::Mutex<Vec<usize>>,
    }

    impl DownloadSink for ChunkRecorder {
        fn list_root(&self) -> Result<Vec<String>> {
            Ok(Vec::new())
        }

        fn write_file(&self, _name: &str, _bytes: &[u8]) -> Result<()> {
            panic!("the streaming path must not fall back to a whole-file write")
        }

        fn write_file_from_path(&self, _name: &str, source: &Path) -> Result<()> {
            copy_in_chunks(source, |chunk| {
                self.sizes.lock().expect("sizes").push(chunk.len());
                Ok(())
            })
        }
    }

    #[test]
    fn a_large_staged_file_is_copied_in_more_than_one_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = dir.path().join("narration.m4b");
        let length = 64 * 1024 * 1024;
        std::fs::write(&source, vec![7u8; length]).expect("staged file");
        let sink = ChunkRecorder {
            sizes: std::sync::Mutex::new(Vec::new()),
        };
        sink.write_file_from_path("An Author - A Book/01.m4b", &source)
            .expect("copy");
        let sizes = sink.sizes.lock().expect("sizes");
        assert!(
            sizes.len() > 1,
            "a 64 MB narration cannot arrive in one write: {sizes:?}"
        );
        assert_eq!(sizes.iter().sum::<usize>(), length);
        assert!(
            sizes.iter().all(|size| *size <= COPY_CHUNK),
            "no read may exceed the copy buffer"
        );
    }
}
