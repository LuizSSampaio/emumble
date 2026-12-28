use std::io::Write;
use std::os::fd::AsRawFd;

use pipewire::spa::buffer::DataType;

use super::{MappedFdGuard, MmapError, checked_chunk_range, normalize_chunk_offset};

#[test]
fn chunk_offset_normalization_and_range_validation() {
    assert_eq!(normalize_chunk_offset(0, 1024), 0);
    assert_eq!(normalize_chunk_offset(1025, 1024), 1);
    assert_eq!(normalize_chunk_offset(17, 0), 17);
    assert_eq!(checked_chunk_range(4, 8, 12).unwrap(), 4..12);
    assert!(matches!(
        checked_chunk_range(12, 8, 12),
        Err(MmapError::InvalidRange)
    ));
    assert!(matches!(
        checked_chunk_range(8, u32::MAX, 16),
        Err(MmapError::InvalidRange)
    ));
    assert!(matches!(
        checked_chunk_range(0, 0, 12),
        Err(MmapError::InvalidRange)
    ));
}

#[test]
fn map_read_honors_fd_offset_and_rejects_invalid_inputs() {
    assert!(matches!(
        MappedFdGuard::map_read(-1, DataType::MemFd, 0, 16),
        Err(MmapError::InvalidFd)
    ));
    assert!(matches!(
        MappedFdGuard::map_read(0, DataType::MemPtr, 0, 16),
        Err(MmapError::UnsupportedDataType)
    ));

    let path = std::env::temp_dir().join(format!(
        "emumble-mmap-{}-{:?}.bin",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .expect("create temp file");
    file.write_all(&vec![0u8; 4096]).expect("write page 0");
    file.write_all(&[7u8; 32]).expect("write page 1 marker");
    file.flush().expect("flush");
    let fd = file.as_raw_fd();

    let guard = MappedFdGuard::map_read(fd, DataType::MemFd, 4096, 16).expect("map second page");
    assert_eq!(guard.as_slice(), &[7u8; 16]);
    drop(guard);
    drop(file);
    let _ = std::fs::remove_file(path);
}
