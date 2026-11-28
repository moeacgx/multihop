//! Origin certificate material: CSR generation and local storage of the certificate and key.
//!
//! Cloudflare Origin CA signs a CSR that we generate locally, so the private key never leaves
//! this machine. Files live under `<MULTIHOP_CERT_DIR>/<root domain>/` (outside the repository).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};

use super::types::CloudflareError;

#[derive(Debug, Clone)]
pub struct CertFiles {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
}

/// Per-domain file locations, so one domain never overwrites another's certificate.
/// The caller must have validated `root_domain` (no path separators).
pub fn cert_files_for(cert_dir: &Path, root_domain: &str) -> CertFiles {
    let dir = cert_dir.join(root_domain);
    CertFiles {
        cert_path: dir.join("origin.pem"),
        key_path: dir.join("origin.key"),
    }
}

/// True when both files exist and are non-empty (a previous attempt already issued the certificate).
pub fn origin_cert_exists(files: &CertFiles) -> bool {
    let non_empty = |p: &Path| fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false);
    non_empty(&files.cert_path) && non_empty(&files.key_path)
}

pub struct GeneratedKey {
    pub csr_pem: String,
    pub key_pem: String,
}

/// ECDSA P-256 key pair and a CSR covering `root_domain` and `*.root_domain` (Origin CA type `origin-ecc`).
pub fn generate_csr(root_domain: &str) -> Result<GeneratedKey, CloudflareError> {
    let err = |e: rcgen::Error| {
        CloudflareError::CertificateFailed(format!("CSR generation failed: {}", e))
    };
    let key_pair = KeyPair::generate().map_err(err)?;
    let mut params =
        CertificateParams::new(vec![root_domain.to_string(), format!("*.{}", root_domain)])
            .map_err(err)?;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, root_domain);
    let csr = params.serialize_request(&key_pair).map_err(err)?;
    Ok(GeneratedKey {
        csr_pem: csr.pem().map_err(err)?,
        key_pem: key_pair.serialize_pem(),
    })
}

/// Write the private key (owner-only on Unix) and the certificate.
pub fn write_origin_cert(
    files: &CertFiles,
    cert_pem: &str,
    key_pem: &str,
) -> Result<(), CloudflareError> {
    let io = |what: &str, e: std::io::Error| {
        CloudflareError::CertificateFailed(format!("{}: {}", what, e))
    };
    if let Some(dir) = files.cert_path.parent() {
        fs::create_dir_all(dir).map_err(|e| io("create certificate directory", e))?;
        restrict_dir(dir).map_err(|e| io("restrict certificate directory", e))?;
    }
    write_private_file(&files.key_path, key_pem.as_bytes())
        .map_err(|e| io("write private key", e))?;
    fs::write(&files.cert_path, cert_pem).map_err(|e| io("write certificate", e))?;
    Ok(())
}

#[cfg(unix)]
fn restrict_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn restrict_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    // `mode` only applies when the file is created; tighten a pre-existing file as well
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // No mode bits on this platform: access follows the ACL inherited from the certificate
    // directory, so MULTIHOP_CERT_DIR must be readable by the service account only.
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("multihop-cert-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn csr_and_key_are_pem() {
        let generated = generate_csr("example.com").unwrap();
        assert!(generated.csr_pem.contains("BEGIN CERTIFICATE REQUEST"));
        assert!(generated.key_pem.contains("PRIVATE KEY"));
    }

    #[test]
    fn files_are_per_domain_and_existing_ones_are_detected() {
        let dir = temp_dir("write");
        let a = cert_files_for(&dir, "a.com");
        let b = cert_files_for(&dir, "b.com");
        assert_ne!(a.cert_path, b.cert_path);
        assert_ne!(a.key_path, b.key_path);
        assert!(!origin_cert_exists(&a));

        write_origin_cert(&a, "CERT-A", "KEY-A").unwrap();
        write_origin_cert(&b, "CERT-B", "KEY-B").unwrap();
        assert!(origin_cert_exists(&a));
        assert_eq!(fs::read_to_string(&a.cert_path).unwrap(), "CERT-A");
        assert_eq!(fs::read_to_string(&b.key_path).unwrap(), "KEY-B");
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn private_key_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perm");
        let files = cert_files_for(&dir, "example.com");
        write_origin_cert(&files, "CERT", "KEY").unwrap();
        let mode = fs::metadata(&files.key_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::remove_dir_all(&dir).ok();
    }
}
