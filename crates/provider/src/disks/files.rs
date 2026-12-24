//! What the disk import needs from the file system and `std` does not give.
//! Everything here blocks.

use std::path::Path;

/// What tells two folders apart, also when they are reached by two paths.
pub type Identity = (u64, u64);

#[cfg(unix)]
pub fn identity(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;

    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
pub fn identity(_path: &Path) -> Option<Identity> {
    None
}

/// The mount a path is in. `None` where the system does not say.
#[cfg(target_os = "linux")]
fn mount_id(path: &Path) -> Option<u64> {
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};

    let found = statx(CWD, path, AtFlags::empty(), StatxFlags::MNT_ID).ok()?;
    (found.stx_mask & StatxFlags::MNT_ID.bits() != 0).then_some(found.stx_mnt_id)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn mount_id(_path: &Path) -> Option<u64> {
    None
}

/// How many mounts lie on the way to `path`. An unmounted share leaves an
/// empty folder, and one less. A folder mounted from the same device as its
/// parent only shows in the mount's own number.
#[cfg(unix)]
pub fn mount_depth(path: &Path) -> usize {
    use std::os::unix::fs::MetadataExt;

    // Opening it wakes a share that is mounted on demand; a look at its name
    // alone may not.
    drop(std::fs::read_dir(path));
    let mut mounts: Vec<(u64, Option<u64>)> = path
        .ancestors()
        .filter_map(|folder| Some((std::fs::metadata(folder).ok()?.dev(), mount_id(folder))))
        .collect();
    mounts.dedup();
    mounts.len()
}

#[cfg(not(unix))]
pub fn mount_depth(_path: &Path) -> usize {
    0
}

/// Whether the folder is there with every mount it had, and so not the empty
/// folder an unmounted share leaves.
pub fn is_there(path: &Path, depth: usize) -> bool {
    let found = mount_depth(path);
    path.is_dir() && found >= depth
}

/// Whether this is the empty folder an unmounted share leaves. One that holds
/// something is the owner's, whatever is mounted.
pub fn is_empty_mount(path: &Path, known_depth: Option<usize>) -> bool {
    let is_empty = || std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none());
    known_depth.is_some_and(|known| mount_depth(path) < known) && is_empty()
}

/// Whether a file can go from one folder to the other by a rename: the same
/// file system reached by two mounts does not allow it.
#[cfg(target_os = "linux")]
pub fn is_one_mount(left: &Path, right: &Path) -> bool {
    let is_one_device = identity(left)
        .zip(identity(right))
        .is_some_and(|(left, right)| left.0 == right.0);
    // Without mount ids, an older system is asked by the device alone.
    is_one_device && mount_id(left) == mount_id(right)
}

#[cfg(not(target_os = "linux"))]
pub fn is_one_mount(left: &Path, right: &Path) -> bool {
    identity(left)
        .zip(identity(right))
        .is_some_and(|(left, right)| left.0 == right.0)
}

/// When the file last changed in any way. A copy that keeps the original's
/// modified time still shows here while it is written.
#[cfg(unix)]
pub fn changed_at(metadata: &std::fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;

    metadata.mtime().max(metadata.ctime())
}

#[cfg(not(unix))]
pub fn changed_at(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Asks the system instead of writing a test file: these folders are the
/// owner's.
#[cfg(unix)]
pub fn is_writable(path: &Path) -> bool {
    use rustix::fs::{Access, access};

    access(path, Access::WRITE_OK | Access::EXEC_OK).is_ok()
}

#[cfg(not(unix))]
pub fn is_writable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| !metadata.permissions().readonly())
}

#[cfg(unix)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    let space = rustix::fs::statvfs(path).ok()?;
    space.f_bavail.checked_mul(space.f_frsize)
}

#[cfg(not(unix))]
pub fn free_bytes(path: &Path) -> Option<u64> {
    let health = crate::health::disk_health(&[path.to_owned()]);
    u64::try_from(health.first()?.free_bytes?).ok()
}

/// Renames, and never replaces what is there.
#[cfg(unix)]
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;

    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Some network shares cannot promise it: look first.
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => rename_after_look(from, to),
        result => result.map_err(Into::into),
    }
}

#[cfg(not(unix))]
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_after_look(from, to)
}

fn rename_after_look(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(to) {
        Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::rename(from, to),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_never_replaces() {
        let folder = tempfile::tempdir().unwrap();
        let (one, two) = (folder.path().join("one"), folder.path().join("two"));
        std::fs::write(&one, b"1").unwrap();
        std::fs::write(&two, b"2").unwrap();
        for rename in [rename_new, rename_after_look] {
            let error = rename(&one, &two).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&two).unwrap(), b"2");
        }
        rename_new(&one, &folder.path().join("three")).unwrap();
        assert!(!one.exists());
    }
}
