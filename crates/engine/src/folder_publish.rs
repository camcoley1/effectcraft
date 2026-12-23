//! A new folder of files, published next to existing ones in one step that replaces nothing
//! ([`crate::FsServices`]'s [`crate::Services::publish_folder`]).
//!
//! The files are written into a fresh temporary folder in the destination's parent, then the
//! temporary folder takes the destination's name. That rename is the check that the name is
//! free: there is no test beforehand, so a folder that appears in the meantime is never
//! replaced, and the next numbered name (`<name> (2)`, `<name> (3)`…) is tried instead.
//!
//! What is atomic where:
//! - Linux and macOS: the publication is one `renameat2(RENAME_NOREPLACE)` (Linux) or
//!   `renameatx_np(RENAME_EXCL)` (macOS) call, which fails if anything (folder, file, link) has
//!   the name. Nothing below the parent folder is reached through a path: every folder is opened
//!   with `O_NOFOLLOW` relative to the one above it, and files are created with
//!   `O_CREAT | O_EXCL | O_NOFOLLOW`, so a symbolic link planted at any name is never followed. A
//!   file system without the no-replace rename (some network and FUSE file systems) gets the
//!   portable fallback: creating the destination folder claims the name (`mkdir` fails if
//!   anything has it), and the rename then replaces only that empty folder, which POSIX
//!   `rename` does in one step and never does for a folder with anything in it.
//! - Windows: creating the destination folder claims the name (it fails if anything has it), and
//!   the temporary folder's top-level entries then move into it one by one. Each move is atomic,
//!   the whole publication is not: another program can see the new folder partly filled for a
//!   moment, and a failure moves back what moved and removes the claimed folder. Windows has no
//!   handle-relative file creation in `std`, so links are checked before each step rather than
//!   refused by the system call; a program racing the import inside the parent folder could still
//!   swap a folder for a junction between the check and the use.
//!
//! The file data is flushed to disk before the publication (`sync_all`), and on Unix the parent
//! folder after it.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The highest number tried after the plain name: `<name> (999)`.
pub(crate) const MAX_NUMBER: u32 = 999;

/// `name`, or `name (n)` from the second try on.
pub(crate) fn numbered(name: &str, n: u32) -> String {
    if n <= 1 { name.to_string() } else { format!("{name} ({n})") }
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

/// One plain name: not empty, not `.` or `..`, no separator or NUL.
fn is_plain(c: &str) -> bool {
    !c.is_empty() && c != "." && c != ".." && !c.contains(['/', '\\', '\0'])
}

/// A file's `/`-separated path inside the new folder, as plain names (the last one the file's).
fn components(rel: &str) -> io::Result<Vec<&str>> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().all(|c| is_plain(c)) { Ok(parts) } else { Err(invalid(format!("`{rel}` is not a plain relative file path"))) }
}

/// Check the folder name and every file path before anything is created.
fn check(name: &str, files: &[(&str, &[u8])]) -> io::Result<()> {
    if !is_plain(name) {
        return Err(invalid(format!("`{name}` is not a plain folder name")));
    }
    let mut seen = std::collections::HashSet::new();
    for (rel, _) in files {
        components(rel)?;
        if !seen.insert(*rel) {
            return Err(invalid(format!("`{rel}` is listed twice")));
        }
    }
    Ok(())
}

/// Every folder the files are in (`a`, `a/b`…), deepest first, each once.
fn folders_deepest_first<'a>(files: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = vec![];
    for rel in files {
        let mut end = 0;
        while let Some(i) = rel[end..].find('/') {
            end += i;
            if !out.contains(&&rel[..end]) {
                out.push(&rel[..end]);
            }
            end += 1;
        }
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    out
}

/// The default writer: all the bytes, flushed to disk.
pub(crate) fn write_all_synced(f: &mut std::fs::File, data: &[u8]) -> io::Result<()> {
    f.write_all(data)?;
    f.sync_all()
}

/// A temporary folder's name, unique to this process and attempt; hidden and ending in `.tmp`.
fn temp_name(name: &str, n: u64) -> String {
    // Bounded, so a long destination name still fits a file name.
    let short: String = name.chars().take(64).collect();
    format!(".{short}.effectcraft-{}-{n}.tmp", std::process::id())
}

fn next_temp() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn with_cleanup_note(e: io::Error, what: &Path, cleanup: io::Result<()>) -> io::Error {
    match cleanup {
        Ok(()) => e,
        Err(c) => io::Error::new(e.kind(), format!("{e}; {} could not be removed: {c}", what.display())),
    }
}

fn taken(name: &str) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, format!("“{name}” and its numbered names up to ({MAX_NUMBER}) are all taken"))
}

/// Create a new folder in `parent` named `name` (or the first free `name (n)`) holding exactly
/// `files`, and return its path. `write` writes one file's bytes; `before_publish` is called with
/// each name right before it is tried (tests make it appear there).
pub(crate) fn publish_with(
    parent: &Path,
    name: &str,
    files: &[(&str, &[u8])],
    write: &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>,
    before_publish: &mut dyn FnMut(&Path),
) -> io::Result<PathBuf> {
    check(name, files)?;
    #[cfg(unix)]
    {
        unix::publish(parent, name, files, write, before_publish)
    }
    #[cfg(not(unix))]
    {
        portable::publish(parent, name, files, write, before_publish)
    }
}

/// Remove a folder [`publish_with`] made: the `files` it was given, the folders they are in, and
/// the folder itself. Anything else found there stays, and the folder holding it with it (an
/// error says so); files already gone are not an error.
pub(crate) fn remove_published(folder: &Path, files: &[&str]) -> io::Result<()> {
    for rel in files {
        components(rel)?;
    }
    #[cfg(unix)]
    {
        unix::remove_published(folder, files)
    }
    #[cfg(not(unix))]
    {
        portable::remove_published(folder, files)
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::path::{Path, PathBuf};

    use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, renameat, unlinkat};
    use rustix::io::Errno;

    use super::{MAX_NUMBER, components, folders_deepest_first, next_temp, numbered, taken, temp_name, with_cleanup_note};

    /// A folder below the parent: never through a symbolic link.
    const DIR: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
    /// A new file: fails if anything, a link included, has the name.
    const NEW_FILE: OFlags = OFlags::WRONLY.union(OFlags::CREATE).union(OFlags::EXCL).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    fn open_parent(parent: &Path) -> io::Result<OwnedFd> {
        // The parent itself may be reached through links: that is where the user put the file.
        let p = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        Ok(openat(CWD, p, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?)
    }

    /// The folder `rel` below `root`, opened one name at a time without following links.
    fn open_below(root: BorrowedFd<'_>, rel: &str) -> rustix::io::Result<OwnedFd> {
        let mut parts = rel.split('/');
        let first = parts.next().unwrap_or(".");
        let mut fd = openat(root, first, DIR, Mode::empty())?;
        for p in parts {
            fd = openat(&fd, p, DIR, Mode::empty())?;
        }
        Ok(fd)
    }

    fn make_temp(parent: BorrowedFd<'_>, name: &str) -> io::Result<(String, OwnedFd)> {
        let mut last = None;
        for _ in 0..16 {
            let tmp = temp_name(name, next_temp());
            match mkdirat(parent, tmp.as_str(), Mode::from_raw_mode(0o777)) {
                Ok(()) => return Ok((tmp.clone(), openat(parent, tmp.as_str(), DIR, Mode::empty())?)),
                Err(Errno::EXIST) => last = Some(Errno::EXIST),
                Err(e) => return Err(e.into()),
            }
        }
        Err(last.map_or_else(|| io::Error::other("no free temporary folder name"), Into::into))
    }

    fn fill(root: &OwnedFd, files: &[(&str, &[u8])], write: &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>) -> io::Result<()> {
        let mut dirs: std::collections::HashMap<String, OwnedFd> = std::collections::HashMap::new();
        for (rel, data) in files {
            let parts = components(rel)?;
            let Some((file, folders)) = parts.split_last() else { continue };
            let mut key = String::new();
            for f in folders {
                let above = key.clone();
                if !key.is_empty() {
                    key.push('/');
                }
                key.push_str(f);
                if dirs.contains_key(&key) {
                    continue;
                }
                let fd = {
                    let at = if above.is_empty() { root.as_fd() } else { dirs.get(&above).map(AsFd::as_fd).ok_or_else(|| io::Error::other("folder lost"))? };
                    mkdirat(at, *f, Mode::from_raw_mode(0o777))?;
                    openat(at, *f, DIR, Mode::empty())?
                };
                dirs.insert(key.clone(), fd);
            }
            let at = if key.is_empty() { root.as_fd() } else { dirs.get(&key).map(AsFd::as_fd).ok_or_else(|| io::Error::other("folder lost"))? };
            let mut out = std::fs::File::from(openat(at, *file, NEW_FILE, Mode::from_raw_mode(0o666))?);
            write(&mut out, data).map_err(|e| io::Error::new(e.kind(), format!("{rel}: {e}")))?;
        }
        Ok(())
    }

    /// Remove `files`, then their folders, below `root`; not `root` itself.
    fn remove_files(root: BorrowedFd<'_>, files: &[&str]) -> io::Result<()> {
        let mut first: Option<io::Error> = None;
        let mut keep = |r: rustix::io::Result<()>, what: &str| match r {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(e) => {
                if first.is_none() {
                    first = Some(io::Error::new(io::Error::from(e).kind(), format!("{what}: {e}")));
                }
            }
        };
        for rel in files {
            let r = match rel.rsplit_once('/') {
                None => unlinkat(root, *rel, AtFlags::empty()),
                Some((dir, file)) => open_below(root, dir).and_then(|d| unlinkat(&d, file, AtFlags::empty())),
            };
            keep(r, rel);
        }
        for dir in folders_deepest_first(files.iter().copied()) {
            let r = match dir.rsplit_once('/') {
                None => unlinkat(root, dir, AtFlags::REMOVEDIR),
                Some((above, last)) => open_below(root, above).and_then(|d| unlinkat(&d, last, AtFlags::REMOVEDIR)),
            };
            keep(r, dir);
        }
        first.map_or(Ok(()), Err)
    }

    /// Give the temporary folder `tmp` the name `to`, unless something has that name.
    fn rename_no_replace(parent: BorrowedFd<'_>, tmp: &str, to: &str) -> rustix::io::Result<()> {
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        {
            match rustix::fs::renameat_with(parent, tmp, parent, to, rustix::fs::RenameFlags::NOREPLACE) {
                Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => claim_and_rename(parent, tmp, to),
                r => r,
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
        {
            claim_and_rename(parent, tmp, to)
        }
    }

    /// Without a no-replace rename: creating `to` claims the name, and POSIX `rename` replaces
    /// a folder only when it is empty, so at worst the empty folder just made is replaced.
    fn claim_and_rename(parent: BorrowedFd<'_>, tmp: &str, to: &str) -> rustix::io::Result<()> {
        mkdirat(parent, to, Mode::from_raw_mode(0o777))?;
        renameat(parent, tmp, parent, to).inspect_err(|_| {
            // Only an empty folder can be removed: never something another program put there.
            let _ = unlinkat(parent, to, AtFlags::REMOVEDIR);
        })
    }

    pub(super) fn publish(
        parent_path: &Path,
        name: &str,
        files: &[(&str, &[u8])],
        write: &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>,
        before_publish: &mut dyn FnMut(&Path),
    ) -> io::Result<PathBuf> {
        let parent = open_parent(parent_path)?;
        let (tmp, root) = make_temp(parent.as_fd(), name)?;
        let published = fill(&root, files, write).and_then(|()| {
            for n in 1..=MAX_NUMBER {
                let to = numbered(name, n);
                before_publish(&parent_path.join(&to));
                match rename_no_replace(parent.as_fd(), &tmp, &to) {
                    Ok(()) => return Ok(to),
                    // Taken (by anything: a folder, a file, a link): the next number.
                    Err(Errno::EXIST | Errno::NOTEMPTY | Errno::NOTDIR | Errno::ISDIR) => continue,
                    Err(e) => return Err(e.into()),
                }
            }
            Err(taken(name))
        });
        match published {
            Ok(to) => {
                // The new name on disk too; the data already is.
                let _ = rustix::fs::fsync(&parent);
                Ok(parent_path.join(to))
            }
            Err(e) => {
                let cleanup = remove_files(root.as_fd(), &files.iter().map(|(r, _)| *r).collect::<Vec<_>>())
                    .and_then(|()| Ok(unlinkat(&parent, tmp.as_str(), AtFlags::REMOVEDIR)?));
                Err(with_cleanup_note(e, &parent_path.join(&tmp), cleanup))
            }
        }
    }

    pub(super) fn remove_published(folder: &Path, files: &[&str]) -> io::Result<()> {
        let name = folder.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("{} is not a folder name", folder.display())))?;
        let parent = open_parent(folder.parent().unwrap_or(Path::new("")))?;
        let root = match openat(&parent, name, DIR, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(()),
            Err(e) => return Err(io::Error::new(io::Error::from(e).kind(), format!("{}: {e}", folder.display()))),
        };
        remove_files(root.as_fd(), files)?;
        match unlinkat(&parent, name, AtFlags::REMOVEDIR) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(io::Error::new(io::Error::from(e).kind(), format!("{}: {e}", folder.display()))),
        }
    }
}

/// Path-based publication: Windows, and the Unix tests that check it.
#[cfg(any(not(unix), test))]
pub(crate) mod portable {
    use std::io;
    use std::path::{Path, PathBuf};

    use super::{MAX_NUMBER, components, folders_deepest_first, next_temp, numbered, taken, temp_name, with_cleanup_note};

    /// `p` is a real folder, not a link or junction to one.
    fn real_dir(p: &Path) -> io::Result<()> {
        let m = std::fs::symlink_metadata(p)?;
        if m.file_type().is_symlink() || !m.is_dir() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} is not a plain folder", p.display())));
        }
        Ok(())
    }

    fn join(root: &Path, rel: &str) -> PathBuf {
        rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c))
    }

    fn make_temp(parent: &Path, name: &str) -> io::Result<PathBuf> {
        let mut last = None;
        for _ in 0..16 {
            let tmp = parent.join(temp_name(name, next_temp()));
            match std::fs::create_dir(&tmp) {
                Ok(()) => return Ok(tmp),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| io::Error::other("no free temporary folder name")))
    }

    fn fill(root: &Path, files: &[(&str, &[u8])], write: &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>) -> io::Result<()> {
        let mut made = std::collections::HashSet::new();
        for (rel, data) in files {
            let parts = components(rel)?;
            let Some((file, folders)) = parts.split_last() else { continue };
            let mut at = root.to_path_buf();
            real_dir(&at)?;
            for f in folders {
                at.push(f);
                if made.insert(at.clone()) {
                    std::fs::create_dir(&at)?;
                }
                real_dir(&at)?;
            }
            let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(at.join(file))?;
            write(&mut out, data).map_err(|e| io::Error::new(e.kind(), format!("{rel}: {e}")))?;
        }
        Ok(())
    }

    fn remove_files(root: &Path, files: &[&str]) -> io::Result<()> {
        let mut first = None;
        let mut keep = |r: io::Result<()>| match r {
            Err(e) if e.kind() != io::ErrorKind::NotFound && first.is_none() => first = Some(e),
            _ => {}
        };
        for rel in files {
            let p = join(root, rel);
            keep(p.parent().map_or(Ok(()), real_dir).and_then(|()| std::fs::remove_file(&p)));
        }
        for dir in folders_deepest_first(files.iter().copied()) {
            let p = join(root, dir);
            keep(real_dir(&p).and_then(|()| std::fs::remove_dir(&p)));
        }
        first.map_or(Ok(()), Err)
    }

    /// The first `/`-separated name of each file, in order, each once.
    fn tops<'a>(files: &[(&'a str, &[u8])]) -> Vec<&'a str> {
        let mut out = vec![];
        for (rel, _) in files {
            let top = rel.split('/').next().unwrap_or(rel);
            if !out.contains(&top) {
                out.push(top);
            }
        }
        out
    }

    /// Move the temporary folder's entries into the claimed, empty `to`; on failure move them back.
    fn move_into(tmp: &Path, to: &Path, tops: &[&str]) -> io::Result<()> {
        for (i, top) in tops.iter().enumerate() {
            if let Err(e) = real_dir(to).and_then(|()| std::fs::rename(tmp.join(top), to.join(top))) {
                for back in &tops[..i] {
                    let _ = std::fs::rename(to.join(back), tmp.join(back));
                }
                let _ = std::fs::remove_dir(to);
                return Err(e);
            }
        }
        std::fs::remove_dir(tmp)
    }

    pub(crate) fn publish(
        parent: &Path,
        name: &str,
        files: &[(&str, &[u8])],
        write: &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>,
        before_publish: &mut dyn FnMut(&Path),
    ) -> io::Result<PathBuf> {
        let tmp = make_temp(parent, name)?;
        let published = fill(&tmp, files, write).and_then(|()| {
            for n in 1..=MAX_NUMBER {
                let to = parent.join(numbered(name, n));
                before_publish(&to);
                // Creating it is the check: it fails if anything has the name.
                match std::fs::create_dir(&to) {
                    Ok(()) => return move_into(&tmp, &to, &tops(files)).map(|()| to),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
            Err(taken(name))
        });
        published.map_err(|e| {
            let cleanup = remove_files(&tmp, &files.iter().map(|(r, _)| *r).collect::<Vec<_>>()).and_then(|()| std::fs::remove_dir(&tmp));
            with_cleanup_note(e, &tmp, cleanup)
        })
    }

    pub(crate) fn remove_published(folder: &Path, files: &[&str]) -> io::Result<()> {
        match real_dir(folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            r => r?,
        }
        remove_files(folder, files)?;
        std::fs::remove_dir(folder)
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::{Path, PathBuf};

    use super::{numbered, portable, publish_with, remove_published, write_all_synced};

    type Publish = fn(&Path, &str, &[(&str, &[u8])], &mut dyn FnMut(&mut std::fs::File, &[u8]) -> io::Result<()>, &mut dyn FnMut(&Path)) -> io::Result<PathBuf>;

    /// The host's publication and the path-based one Windows uses: both must keep every rule.
    const BOTH: [(&str, Publish); 2] = [("host", publish_with), ("portable", portable::publish)];

    const FILES: [(&str, &[u8]); 3] = [("1/clip.png", b"one"), ("1/clip2.png", b"two"), ("7/a.wav", b"three")];

    /// Every file below `d`, as `/`-separated paths relative to it, sorted.
    fn tree(d: &Path) -> Vec<String> {
        fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
                let m = std::fs::symlink_metadata(&e).unwrap();
                if m.is_dir() {
                    walk(root, &e, out);
                } else {
                    out.push(e.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut out = vec![];
        walk(d, d, &mut out);
        out.sort();
        out
    }

    #[test]
    fn a_new_folder_holds_exactly_the_files() {
        for (kind, publish) in BOTH {
            let parent = tempfile::tempdir().unwrap();
            let out = publish(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
            assert_eq!(out, parent.path().join("T Media"), "{kind}");
            assert_eq!(tree(parent.path()), ["T Media/1/clip.png", "T Media/1/clip2.png", "T Media/7/a.wav"], "{kind}: no temporary folder left");
            assert_eq!(std::fs::read(out.join("7").join("a.wav")).unwrap(), b"three", "{kind}");
        }
    }

    /// A name that is taken, by a folder or a file, is never written to: the next number is used.
    #[test]
    fn a_taken_name_gets_the_next_number_and_stays_as_it_was() {
        for (kind, publish) in BOTH {
            let parent = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(parent.path().join("T Media").join("1")).unwrap();
            std::fs::write(parent.path().join("T Media").join("1").join("clip.png"), b"mine").unwrap();
            std::fs::write(parent.path().join("T Media (2)"), b"a file").unwrap();
            let out = publish(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
            assert_eq!(out, parent.path().join(numbered("T Media", 3)), "{kind}");
            assert_eq!(std::fs::read(parent.path().join("T Media").join("1").join("clip.png")).unwrap(), b"mine", "{kind}");
            assert_eq!(std::fs::read(parent.path().join("T Media (2)")).unwrap(), b"a file", "{kind}");
        }
    }

    /// The publication itself is the check: a folder made after the files were written and right
    /// before the name is tried keeps its contents, and the next number is used.
    #[test]
    fn a_folder_that_appears_before_publishing_is_not_replaced() {
        for (kind, publish) in BOTH {
            let parent = tempfile::tempdir().unwrap();
            let mut raced = vec![];
            let mut race = |to: &Path| {
                if to.file_name().is_some_and(|n| n == "T Media") {
                    // Empty, as a rename may replace an empty folder on some systems: it must not.
                    std::fs::create_dir(to).unwrap();
                    raced.push(to.to_path_buf());
                }
            };
            let out = publish(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut race).unwrap();
            assert_eq!(raced.len(), 1, "{kind}");
            assert_eq!(out, parent.path().join("T Media (2)"), "{kind}");
            assert!(std::fs::read_dir(parent.path().join("T Media")).unwrap().next().is_none(), "{kind}: the other folder is untouched");
            assert_eq!(tree(&out), ["1/clip.png", "1/clip2.png", "7/a.wav"], "{kind}");
        }
    }

    /// A write that fails halfway (after part of a file) leaves nothing: no folder, no temporary
    /// folder, no file.
    #[test]
    fn a_write_that_fails_halfway_leaves_nothing() {
        for (kind, publish) in BOTH {
            let parent = tempfile::tempdir().unwrap();
            std::fs::write(parent.path().join("other.txt"), b"x").unwrap();
            let mut n = 0;
            let mut write = |f: &mut std::fs::File, data: &[u8]| {
                n += 1;
                if n == 2 {
                    use std::io::Write;
                    f.write_all(&data[..1])?;
                    return Err(io::Error::other("disk full"));
                }
                write_all_synced(f, data)
            };
            let mut tried = 0;
            let e = publish(parent.path(), "T Media", &FILES, &mut write, &mut |_| tried += 1).unwrap_err();
            assert!(e.to_string().contains("disk full") && e.to_string().contains("clip2.png"), "{kind}: {e}");
            assert_eq!(tried, 0, "{kind}: nothing was published");
            assert_eq!(tree(parent.path()), ["other.txt"], "{kind}");
        }
    }

    /// A symbolic link at the destination's name is a taken name: nothing is written through it.
    #[cfg(unix)]
    #[test]
    fn a_link_at_the_name_is_not_followed() {
        for (kind, publish) in BOTH {
            let parent = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), parent.path().join("T Media")).unwrap();
            std::os::unix::fs::symlink(outside.path().join("missing"), parent.path().join("T Media (2)")).unwrap();
            let out = publish(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
            assert_eq!(out, parent.path().join("T Media (3)"), "{kind}");
            assert!(tree(outside.path()).is_empty(), "{kind}: nothing written through a link");
            assert!(std::fs::symlink_metadata(parent.path().join("T Media")).unwrap().file_type().is_symlink(), "{kind}");
        }
    }

    /// The parent may be reached through a link (that is where the user keeps the template).
    #[cfg(unix)]
    #[test]
    fn a_parent_reached_through_a_link_is_fine() {
        let real = tempfile::tempdir().unwrap();
        let links = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(real.path(), links.path().join("here")).unwrap();
        let out = publish_with(&links.path().join("here"), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
        assert_eq!(tree(&real.path().join("T Media")), tree(&out));
        assert_eq!(tree(&out).len(), FILES.len());
    }

    #[test]
    fn names_that_leave_the_folder_are_refused_before_anything_is_written() {
        let parent = tempfile::tempdir().unwrap();
        for bad in ["../x", "1/../../x", "/abs", "1//x", "", "1/.", "a\\b"] {
            let files: [(&str, &[u8]); 2] = [("1/ok.png", b"ok"), (bad, b"x")];
            assert!(publish_with(parent.path(), "T Media", &files, &mut write_all_synced, &mut |_| {}).is_err(), "{bad:?}");
        }
        for bad in ["..", "a/b", "", "."] {
            assert!(publish_with(parent.path(), bad, &FILES, &mut write_all_synced, &mut |_| {}).is_err(), "{bad:?}");
        }
        assert!(tree(parent.path()).is_empty());
    }

    /// Removing a published folder removes what was published, and nothing else: a file another
    /// program added keeps its folder, and the error says so.
    #[test]
    fn removing_a_published_folder_keeps_what_it_did_not_write() {
        let parent = tempfile::tempdir().unwrap();
        let rels: Vec<&str> = FILES.iter().map(|(r, _)| *r).collect();
        let out = publish_with(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
        remove_published(&out, &rels).unwrap();
        assert!(tree(parent.path()).is_empty());
        remove_published(&out, &rels).unwrap();

        let out = publish_with(parent.path(), "T Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
        std::fs::write(out.join("7").join("theirs.txt"), b"keep").unwrap();
        assert!(remove_published(&out, &rels).is_err());
        assert_eq!(tree(parent.path()), ["T Media/7/theirs.txt"]);
        let out = parent.path().join("U Media");
        let _ = portable::publish(parent.path(), "U Media", &FILES, &mut write_all_synced, &mut |_| {}).unwrap();
        std::fs::write(out.join("1").join("theirs.txt"), b"keep").unwrap();
        assert!(portable::remove_published(&out, &rels).is_err());
        assert_eq!(tree(&out), ["1/theirs.txt"]);
    }
}
