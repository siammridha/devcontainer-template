use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::container::Cmd;

static FILE: RwLock<Option<PathBuf>> = RwLock::new(None);

const IN_CONTAINER: &str = "/usr/local/share/ca-certificates/lookout-proxy.crt";
// It goes to the container as one argument, and Linux allows 128 KB for one.
const LARGEST: u64 = 100_000;
const INSTALL: &str = r#"
command -v update-ca-certificates >/dev/null || {
	echo "The container has no update-ca-certificates. Add the ca-certificates package to its image." >&2
	exit 1
}
mkdir -p "${1%/*}" && printf '%s\n' "$2" >"$1" && chmod 644 "$1" && update-ca-certificates"#;

pub fn file() -> Option<PathBuf> {
    FILE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set(file: Option<PathBuf>) {
    *FILE.write().unwrap_or_else(|e| e.into_inner()) = file;
}

pub fn read(file: &Path) -> Result<String, String> {
    let failed = |e| format!("{}: {e}", file.display());
    if fs::metadata(file).map_err(failed)?.len() > LARGEST {
        return Err("The certificate file is too large. The limit is 100 KB.".into());
    }
    let bytes = fs::read(file).map_err(failed)?;
    let text = String::from_utf8_lossy(&bytes);
    if text.contains("PRIVATE KEY-----") {
        return Err(
            "This file has a private key in it. Choose the file with only the certificate.".into(),
        );
    }
    if !text.contains("-----BEGIN CERTIFICATE-----") {
        return Err(
            "This is not a text (PEM) certificate. The file must have a BEGIN CERTIFICATE line."
                .into(),
        );
    }
    Ok(text.into_owned())
}

pub(crate) fn install_cmd(id: &str, certificate: &str) -> Cmd {
    let args = [
        "exec",
        "-u",
        "root",
        id,
        "sh",
        "-c",
        INSTALL,
        "sh",
        IN_CONTAINER,
        certificate,
    ];
    Cmd::new("docker", &args)
}

/// Node does not read the system's list of certificates.
pub fn node_env() -> Option<String> {
    file().map(|_| format!("NODE_EXTRA_CA_CERTS={IN_CONTAINER}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CERT: &str = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n";

    fn read_back(contents: &[u8]) -> Result<String, String> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("proxy.crt");
        fs::write(&file, contents).unwrap();
        read(&file)
    }

    #[test]
    fn a_text_certificate_is_read() {
        assert_eq!(read_back(CERT.as_bytes()), Ok(CERT.to_string()));
    }

    #[test]
    fn a_private_key_is_refused() {
        let key = "-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n";
        let error = read_back(format!("{key}{CERT}").as_bytes()).unwrap_err();
        assert!(error.contains("private key"), "{error}");
    }

    #[test]
    fn other_files_are_refused() {
        for contents in [&b"hello"[..], b"", b"\x30\x82\xff\xfe"] {
            let error = read_back(contents).unwrap_err();
            assert!(error.contains("BEGIN CERTIFICATE"), "{error}");
        }
        assert!(read_back(CERT.repeat(2000).as_bytes()).is_err());
    }

    #[test]
    fn a_missing_file_is_named() {
        let error = read(Path::new("/no/proxy.crt")).unwrap_err();
        assert!(error.contains("/no/proxy.crt"), "{error}");
        assert!(read(Path::new("/")).is_err());
    }

    #[test]
    fn node_is_told_only_when_a_certificate_is_set() {
        assert_eq!(node_env(), None);
        set(Some("/p/proxy.crt".into()));
        assert_eq!(
            node_env().unwrap(),
            "NODE_EXTRA_CA_CERTS=/usr/local/share/ca-certificates/lookout-proxy.crt"
        );
    }
}
