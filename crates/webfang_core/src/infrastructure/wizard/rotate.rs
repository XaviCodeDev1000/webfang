//! Plan de rotación de identity (pérdida de `identity.key`, §8-rotate).
//!
//! Puro, sin I/O: dado el path de la identity perdida y la lista de archivos
//! `.age` conocidos, produce el plan. `execute_rotation` NO se implementa aquí
//! — requiere las API keys nuevas del usuario (interactivo) para re-cifrar; el
//! wizard interactivo lo hará con este plan como entrada.

use std::path::PathBuf;

/// Plan de rotación: qué se invalida, qué hay que re-cifrar, qué borrar.
///
/// La pérdida de la identity invalida TODOS los ciphertexts cifrados con ella
/// a la vez (tantos providers como usen esa identity) — por eso el plan lista
/// todos los `.age` afectados juntos, nunca de a uno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationPlan {
    /// Ruta de la identity perdida (donde irá la nueva).
    pub identity_path: PathBuf,
    /// Todos los archivos `.age` cifrados con la identity perdida.
    pub affected_files: Vec<PathBuf>,
    /// Note: old `.age` files are orphaned and must be deleted after
    /// re-encrypting (the "just reconfigure" anti-pattern leaves them lying
    /// around looking in use).
    pub orphan_note: String,
}

/// Construye el plan de rotación (puro: sin I/O, sin side-effects).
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
