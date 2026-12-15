//! Identity rotation plan (loss of `identity.key`, §8-rotate).
//!
//! Pure, no I/O: given the lost identity's path and the list of known
//! `.age` files, it produces the plan. `execute_rotation` is NOT implemented
//! here — it requires the user's new API keys (interactive) to re-encrypt;
//! the interactive wizard will do it with this plan as input.

use std::path::PathBuf;

/// Rotation plan: what is invalidated, what must be re-encrypted, what to delete.
///
/// Losing the identity invalidates ALL ciphertexts encrypted with it at
/// once (as many providers as use that identity) — that is why the plan
/// lists every affected `.age` together, never one by one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationPlan {
    /// Path of the lost identity (where the new one will go).
    pub identity_path: PathBuf,
    /// Every `.age` file encrypted with the lost identity.
    pub affected_files: Vec<PathBuf>,
    /// Note: old `.age` files are orphaned and must be deleted after
    /// re-encrypting (the "just reconfigure" anti-pattern leaves them lying
    /// around looking in use).
    pub orphan_note: String,
}

/// Builds the rotation plan (pure: no I/O, no side effects).
#[must_use]
pub fn plan_rotation(
    identity_path: &std::path::Path,
    credential_files: &[PathBuf],
) -> RotationPlan {
    let affected_files = credential_files.to_vec();
    let orphan_note = if affected_files.is_empty() {
        "no known .age files: generate the new identity and configure providers from scratch"
            .to_string()
    } else {
        format!(
            "{} .age file(s) are orphaned (undecryptable with the new identity): re-encrypt each provider with its API key and delete the old ones",
            affected_files.len()
        )
    };
    RotationPlan {
        identity_path: identity_path.to_path_buf(),
        affected_files,
        orphan_note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_lists_all_affected_files_at_once() {
        let files = vec![
            PathBuf::from("/c/a.age"),
            PathBuf::from("/c/b.age"),
            PathBuf::from("/c/c.age"),
        ];
        let plan = plan_rotation(std::path::Path::new("/c/identity.key"), &files);
        assert_eq!(plan.affected_files, files);
        assert_eq!(plan.identity_path, PathBuf::from("/c/identity.key"));
        assert!(
            plan.orphan_note.contains("3 .age file(s)"),
            "the note counts the affected files: {}",
            plan.orphan_note
        );
        assert!(
            plan.orphan_note.contains("delete the old ones"),
            "the note orders deleting the orphans: {}",
            plan.orphan_note
        );
    }

    #[test]
    fn empty_rotation_names_fresh_start() {
        let plan = plan_rotation(std::path::Path::new("/c/identity.key"), &[]);
        assert!(plan.affected_files.is_empty());
        assert!(
            plan.orphan_note.contains("from scratch"),
            "with no files, the plan says so: {}",
            plan.orphan_note
        );
    }
}
