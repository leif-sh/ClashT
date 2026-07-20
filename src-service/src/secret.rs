use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

use clasht_tun_protocol::MAC_BYTES;
use thiserror::Error;

pub struct IpcSecret([u8; MAC_BYTES]);

impl IpcSecret {
    pub fn as_bytes(&self) -> &[u8; MAC_BYTES] {
        &self.0
    }
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum SecretError {
    #[error("the IPC secret is unavailable")]
    Unavailable,
    #[error("the IPC secret file is invalid")]
    InvalidFile,
    #[error("the IPC secret already exists")]
    AlreadyExists,
}

pub fn load(path: &Path) -> Result<IpcSecret, SecretError> {
    let mut file = File::open(path).map_err(|_| SecretError::Unavailable)?;
    let metadata = file.metadata().map_err(|_| SecretError::Unavailable)?;
    if !metadata.is_file() || metadata.len() != MAC_BYTES as u64 {
        return Err(SecretError::InvalidFile);
    }
    let mut secret = [0_u8; MAC_BYTES];
    file.read_exact(&mut secret)
        .map_err(|_| SecretError::InvalidFile)?;
    let mut trailing = [0_u8; 1];
    if file
        .read(&mut trailing)
        .map_err(|_| SecretError::InvalidFile)?
        != 0
    {
        return Err(SecretError::InvalidFile);
    }
    Ok(IpcSecret(secret))
}

pub fn create_new(path: &Path) -> Result<IpcSecret, SecretError> {
    let secret = generate_secret()?;
    write_new(path, &secret)?;
    Ok(IpcSecret(secret))
}

pub fn remove(path: &Path) -> Result<(), SecretError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SecretError::Unavailable),
    }
}

fn generate_secret() -> Result<[u8; MAC_BYTES], SecretError> {
    let mut secret = [0_u8; MAC_BYTES];
    getrandom::fill(&mut secret).map_err(|_| SecretError::Unavailable)?;
    Ok(secret)
}

fn write_new(path: &Path, secret: &[u8; MAC_BYTES]) -> Result<(), SecretError> {
    let parent = path.parent().ok_or(SecretError::Unavailable)?;
    if !parent.is_dir() {
        return Err(SecretError::Unavailable);
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                SecretError::AlreadyExists
            } else {
                SecretError::Unavailable
            }
        })?;
    if file.write_all(secret).is_err() || file.sync_all().is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(SecretError::Unavailable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisions_once_and_loads_exactly_thirty_two_bytes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("service.secret");
        let created = create_new(&path).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(created.as_bytes(), loaded.as_bytes());
        assert_eq!(fs::metadata(&path).unwrap().len(), MAC_BYTES as u64);
        assert!(matches!(create_new(&path), Err(SecretError::AlreadyExists)));
    }

    #[test]
    fn rejects_short_and_long_secrets_without_exposing_bytes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("service.secret");
        for bytes in [vec![0x41; 31], vec![0x42; 33]] {
            fs::write(&path, &bytes).unwrap();
            let error = match load(&path) {
                Ok(_) => panic!("invalid secret was accepted"),
                Err(error) => error,
            };
            assert_eq!(error, SecretError::InvalidFile);
            assert!(!error.to_string().contains("41"));
            assert!(!error.to_string().contains("42"));
        }
    }

    #[test]
    fn removal_is_idempotent_and_never_removes_the_parent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("service.secret");
        create_new(&path).unwrap();
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert!(root.path().is_dir());
    }

    #[test]
    fn concurrent_creation_never_overwrites_the_winner() {
        use std::sync::{Arc, Barrier};

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("service.secret");
        let barrier = Arc::new(Barrier::new(3));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    create_new(&path).map(|secret| *secret.as_bytes())
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(SecretError::AlreadyExists)))
                .count(),
            1
        );
        assert_eq!(fs::metadata(path).unwrap().len(), MAC_BYTES as u64);
    }
}
