//! Why something with a disk could not go on, in words. The page translates
//! the code; these sentences are for the API and the log.

use patina_core::api::DiskProblem;

use super::shares::ShareError;

pub fn sentence(problem: DiskProblem) -> &'static str {
    match problem {
        DiskProblem::NoSpace => {
            "The library's disk does not have enough free space. Free some, and the import goes on."
        }
        DiskProblem::LibraryAway => {
            "The library's folder is not there, or its share is not mounted. Nothing is moved until it is back."
        }
        DiskProblem::TorrentClientAway => {
            "qBittorrent did not answer, so nothing is moved: it may still write to these files."
        }
        DiskProblem::TorrentPaths => {
            "qBittorrent's folders could not be matched with this one. Games it is still downloading wait, and games it shares are copied. Check the path map in Settings."
        }
        DiskProblem::DestinationTaken => "The library already has something in that place.",
        DiskProblem::SourceChanged => {
            "The files changed while they were being moved. They are looked at again."
        }
        DiskProblem::SourceTaken => "Something else is now where the files were on the disk.",
        DiskProblem::FileMissing => "A file or a folder is no longer there.",
        DiskProblem::CopyDiffers => {
            "A copy did not match its original, so nothing was moved. Check the disks."
        }
        DiskProblem::NotWritable => "The Depot may not write there. Give its user write access.",
        DiskProblem::Protected => {
            "The archive holds a console's backup or keys, which are never brought in."
        }
        DiskProblem::ArchiveDamaged => "The archive is damaged, or does not unpack safely.",
        DiskProblem::LibraryChanged => "The files are no longer in the library as they were moved.",
        DiskProblem::HasMore => {
            "Something was added to this game since. Undo that first, or take it out."
        }
        DiskProblem::FilesKept => {
            "Some files could not go back to the disk. They wait in a hidden folder of the library, and are never removed."
        }
        DiskProblem::Interrupted => {
            "The Depot stopped in the middle. The files are back, and go in again by themselves."
        }
        DiskProblem::DiskSilent => "The disk stopped answering. It is looked through again later.",
        DiskProblem::Unreadable => "The Depot may not read this folder.",
        DiskProblem::FolderTaken => {
            "The Depot uses this folder for something else now. Forget this disk, or change that setting."
        }
        DiskProblem::Other => "A disk did not answer as it should. The Depot log says more.",
    }
}

pub fn of_share(error: &ShareError) -> DiskProblem {
    match error {
        ShareError::Unreadable => DiskProblem::Unreadable,
        ShareError::Taken(_) => DiskProblem::FolderTaken,
        ShareError::Away => DiskProblem::DiskSilent,
        ShareError::NoTree | ShareError::Outside => DiskProblem::Other,
    }
}
