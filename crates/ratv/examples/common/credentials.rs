//! Reads and writes the credentials file.

use std::fs::File;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use ratv::{Credentials, ExposeSecret};

/// Reads credentials written by [`write`].
#[allow(dead_code)]
pub(crate) fn load(path: &str) -> Result<Credentials, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    Ok(text.parse().map_err(|_| "invalid credentials file")?)
}

/// Creates a new file that only the owner can read. Fails if the file
/// exists.
#[allow(dead_code)]
pub(crate) fn create(path: &str) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(path)
}

/// Writes credentials to a file from [`create`].
#[allow(dead_code)]
pub(crate) fn write(mut file: File, credentials: &Credentials) -> std::io::Result<()> {
    file.write_all(credentials.to_secret_string().expose_secret().as_bytes())
}
