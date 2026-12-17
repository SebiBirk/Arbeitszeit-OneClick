use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Ein lokaler Pfad ohne Umleitungen ist erforderlich.",
    )
}

fn verify(metadata: &Metadata, directory: bool) -> io::Result<()> {
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(invalid());
    }
    Ok(())
}

fn local_path(path: &Path) -> io::Result<PathBuf> {
    for component in path.components() {
        match component {
            Component::ParentDir => return Err(invalid()),
            Component::Normal(name) if name.to_string_lossy().contains(':') => {
                return Err(invalid());
            }
            Component::Normal(name) if name.to_string_lossy().ends_with(['.', ' ']) => {
                return Err(invalid());
            }
            _ => {}
        }
    }
    let path = std::path::absolute(path)?;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(invalid());
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return Err(invalid());
    };
    if !path.has_root() {
        return Err(invalid());
    }
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // The string is a nul-terminated drive root, kept alive for the call.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err(invalid());
    }
    Ok(path)
}

fn inspect_directories(path: &Path, create: bool) -> io::Result<(PathBuf, Vec<File>)> {
    let path = local_path(path)?;
    let mut current = PathBuf::new();
    let mut parents = Vec::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        let open = || {
            OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                // Prevent a concurrent rename while opening children.
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&current)
        };
        let directory = match open() {
            Ok(directory) => directory,
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
                open()?
            }
            Err(error) => return Err(error),
        };
        verify(&directory.metadata()?, true)?;
        parents.push(directory);
    }
    Ok((path, parents))
}

pub fn directory(path: &Path, create: bool) -> io::Result<PathBuf> {
    Ok(inspect_directories(path, create)?.0)
}

pub fn file_path(path: &Path) -> io::Result<Vec<File>> {
    let path = local_path(path)?;
    let (_, parents) = inspect_directories(path.parent().ok_or_else(invalid)?, false)?;
    match fs::symlink_metadata(path) {
        Ok(metadata) => verify(&metadata, false)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(parents)
}

pub fn open(path: &Path) -> io::Result<File> {
    let _parents = file_path(path)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    verify(&file.metadata()?, false)?;
    Ok(file)
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open(path)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}
