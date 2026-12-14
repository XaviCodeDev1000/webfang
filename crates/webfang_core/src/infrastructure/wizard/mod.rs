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

/// Required §8a message: the wizard shows it before generating the
/// identity on Linux. Without this notice `EncryptedFile` looks "safe by
/// magic" and the user never backs up.
#[must_use]
pub fn wizard_message_for_new_identity(path: &Path) -> String {
    format!(
        "I will create an age identity at {}; if you lose it, you will have to rotate your providers (old .age files will become undecryptable)",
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
            "the message must name the concrete path: {msg}"
        );
        assert!(
            msg.contains("rotate"),
            "the message must name the consequence (rotate), not just the file: {msg}"
        );
    }
}
