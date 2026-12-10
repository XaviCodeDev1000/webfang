//! Provider setup wizard (doc `ai-providers-design.md` §8).
//!
//! Interactive setup, NOT a runtime resolver: during a normal run
//! `AuthSource::resolve()` obtains the credentials; this module only guides
//! initial configuration.
//!
//! §8 contract: the first Linux run generates the identity (SSH model) but
//! says so loudly; two per-OS flows with no unifying abstraction (Linux
//! EncryptedFile vs macOS/Windows Keyring); losing an identity is an explicit
//! rotate (RotationPlan), never a silent reconfigure that leaves orphan .age
//! files.

pub mod identity;
pub mod rotate;

pub use identity::{generate_identity_file, WizardError};
pub use rotate::RotationPlan;

use std::path::Path;

/// Mensaje OBLIGATORIO del §8a: el wizard lo muestra antes de generar la
/// identity en Linux. Sin este aviso `EncryptedFile` parece "seguro por
/// magia" y el usuario nunca hace backup.
#[must_use]
pub fn wizard_message_for_new_identity(path: &Path) -> String {
    format!(
        "voy a crear una identity age en {}; si la perdés, vas a tener que rotar tus providers (los archivos .age viejos quedarán indescifrables)",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_identity_message_names_path_and_rotation() {
        let msg = wizard_message_for_new_identity(std::path::Path::new(
            "/home/u/.config/webfang/identity.key",
        ));
        assert!(
            msg.contains("/home/u/.config/webfang/identity.key"),
            "el mensaje debe nombrar la ruta concreta: {msg}"
        );
        assert!(
            msg.contains("rotar"),
            "el mensaje debe nombrar la consecuencia (rotar), no solo el archivo: {msg}"
        );
    }
}
