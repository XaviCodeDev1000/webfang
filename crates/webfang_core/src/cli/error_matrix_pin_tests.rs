//! Exit-code pin module (split from `error_matrix_tests.rs`, #3570 follow-ups):
//! the fail-closed derivation from `cli/error.rs` constants and the two
//! non-substitutable document scopes, with the in-memory negative controls.
//! Sibling `#[path]` module, same shape as `link_extractor_tests.rs`, keeping
//! both files under the 500-line ratchet.


/// Every `EXIT_*` constant declared in `cli/error.rs`, parsed from the source.
///
/// DERIVED, never hand-listed: the `KNOWN` array this replaces was itself
/// the defect (#3543) — a constant nobody remembered to add to the list
/// passed silently, which is precisely how the fail-open pin worked. Parsing
/// the source makes a new constant fail both scopes below until it is
/// documented.
///
/// Scope boundary, stated rather than left implicit: only `cli/error.rs`
/// feeds this set. `cli/shutdown.rs` declares `EXIT_INTERRUPTED_SIGINT`
/// (130) and `EXIT_INTERRUPTED_SIGTERM` (143), which the Special-cell prose
/// documents instead of a table; they stay outside both table scopes.
fn derived_exit_constants() -> Vec<u8> {
    parse_exit_constants(include_str!("error.rs"))
}

/// The parser behind [`derived_exit_constants`], over any source text, so the
/// fail-closed branch is itself testable with a synthetic declaration (the
/// real `error.rs` is always well-formed).
fn parse_exit_constants(source: &str) -> Vec<u8> {
    let mut codes: Vec<u8> = Vec::new();
    let mut malformed: Vec<&str> = Vec::new();
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("pub const EXIT_") else {
            continue;
        };
        let Some((_, value)) = rest.split_once(": u8 =") else {
            // A declaration that names an EXIT constant but does not parse is
            // a PIN GAP, not a skippable line: silently dropping it would let
            // an undocumented future constant pass both document scopes
            // (R3-001 from the #3570 phase-3 review).
            malformed.push(line.trim());
            continue;
        };
        let value = value.trim().trim_end_matches(';').trim();
        let code: u8 = value
            .parse()
            .unwrap_or_else(|_| panic!("an EXIT_* constant has an unparsable value {value:?}"));
        assert!(
            !codes.contains(&code),
            "two EXIT_* constants carry the code {code} — the numbers must stay unique"
        );
        codes.push(code);
    }
    assert!(
        malformed.is_empty(),
        "EXIT_* declarations with an unexpected shape in cli/error.rs (they must parse as `pub const EXIT_<NAME>: u8 = <literal>;`): {malformed:?}"
    );
    assert!(
        !codes.is_empty(),
        "no EXIT_* constant parsed from cli/error.rs — the parser or the file moved"
    );
    codes
}

/// THE pure comparison both scopes share, free of I/O so the negative
/// control can drive it with in-memory sets (#3543, S9).
///
/// The two sets must be EQUAL in both directions: a code the document
/// names without a constant behind it is invented prose, and a constant
/// the document never names is an undocumented contract.
fn assert_exit_codes_match(derived: &[u8], documented: &[u8], scope: &str) {
    for code in documented {
        assert!(
            derived.contains(code),
            "{scope}: the document names exit code {code} but no EXIT_* constant carries it"
        );
    }
    for code in derived {
        assert!(
            documented.contains(code),
            "{scope}: EXIT_* constant {code} is never named in the document"
        );
    }
}

/// Every exit number declared in a TABLE of the matrix document: the
/// class-defaults table, the four Family tables and the Typed-overrides
/// table (#3543, scope i — the class-defaults table is the one the previous
/// pin left unparsed).
///
/// Prose and the Special-cell sections deliberately stay unparsed: they
/// cite row numbers ("rows 21/22"), not exit codes, and scraping them
/// would invent failures out of citations.
fn matrix_doc_exit_codes(doc: &str) -> Vec<u8> {
    #[derive(PartialEq)]
    enum Table {
        ClassDefaults,
        Family,
        Overrides,
    }

    let mut codes: Vec<u8> = Vec::new();
    let mut table: Option<Table> = None;
    for line in doc.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            table = match rest {
                r if r.starts_with("Default exit codes by class") => Some(Table::ClassDefaults),
                r if r.starts_with("Typed overrides over class defaults") => Some(Table::Overrides),
                _ => None,
            };
            continue;
        }
        if let Some(rest) = line.strip_prefix("### ") {
            table = rest.starts_with("Family").then_some(Table::Family);
            continue;
        }
        let Some(current) = &table else { continue };
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = line
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .map(str::to_owned)
            .collect();
        let exit_cell = match current {
            Table::Family if cells.len() >= 5 => &cells[3],
            Table::Overrides if cells.len() >= 3 => &cells[1],
            Table::ClassDefaults if cells.len() >= 2 => &cells[1],
            _ => continue,
        };
        if exit_cell.starts_with("---") || exit_cell == "Exit" {
            continue;
        }
        for part in exit_cell.split(|c: char| !c.is_ascii_digit()) {
            if part.is_empty() {
                continue;
            }
            let code: u8 = part
                .parse()
                .unwrap_or_else(|_| panic!("matrix exit code {part:?} does not fit u8: {line}"));
            codes.push(code);
        }
    }
    assert!(
        !codes.is_empty(),
        "the matrix tables expose no exit codes — the parser or the document moved"
    );
    codes
}

/// Every exit number declared in the `EXIT CODES` block of the CLI
/// reference (#3543, scope ii). That document is published on its own, so
/// auditing only the matrix would leave it free to rot.
///
/// The block is the captured `--help` output: `  <code>   <description>`
/// rows, terminated by the blank line that precedes `EXAMPLES:`.
fn cli_reference_exit_codes(doc: &str) -> Vec<u8> {
    let mut codes: Vec<u8> = Vec::new();
    let mut inside = false;
    for line in doc.lines() {
        if line.trim_start().starts_with("EXIT CODES:") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if line.trim().is_empty() {
            // The block ends at the first blank line AFTER the rows started.
            if !codes.is_empty() {
                break;
            }
            continue;
        }
        let Some((head, _)) = line.trim_start().split_once(char::is_whitespace) else {
            continue;
        };
        if let Ok(code) = head.parse::<u8>() {
            codes.push(code);
        }
    }
    assert!(
        !codes.is_empty(),
        "the CLI reference exposes no EXIT CODES block — the parser or the document moved"
    );
    codes
}

/// #3543, scope (i): every exit code declared in the tables of
/// `docs/error-classification-matrix.md` must be carried by a constant
/// derived from `cli/error.rs`, and every derived constant must be named
/// there. Adding a constant without documenting it fails HERE.
#[test]
fn matrix_doc_exit_codes_are_exit_constants() {
    const DOC: &str = include_str!("../../../../docs/error-classification-matrix.md");
    let derived = derived_exit_constants();
    let documented = matrix_doc_exit_codes(DOC);
    assert_exit_codes_match(&derived, &documented, "error-classification-matrix.md");
}

/// #3543, scope (ii): the same equality, audited against
/// `docs/src/cli-reference.md` as its own document. Parsing only the
/// matrix does not satisfy this scope, and covering only this document
/// does not satisfy scope (i): the two are not substitutable.
#[test]
fn cli_reference_exit_codes_are_exit_constants() {
    const DOC: &str = include_str!("../../../../docs/src/cli-reference.md");
    let derived = derived_exit_constants();
    let documented = cli_reference_exit_codes(DOC);
    assert_exit_codes_match(&derived, &documented, "cli-reference.md");
}

/// The negative control (#3543, S9), exercised on the SAME pure helper the
/// two scopes use — never by adding, renaming or mutating a production
/// `EXIT_*` constant to stage the failure.
///
/// Both directions are proven in memory: a code the document names with no
/// constant behind it, and a constant the document never names. Each must
/// fail NAMING the synthetic code, which is exactly what an undocumented
/// addition does in production. The positive path — the real derived and
/// documented sets through the same helper — stays green in this test.
#[test]
fn an_undocumented_exit_code_fails_the_comparison_and_real_sets_stay_green() {
    const MATRIX_DOC: &str = include_str!("../../../../docs/error-classification-matrix.md");

    // The two synthetic panics are captured WITHOUT touching the
    // process-global hook (R3-002 from the #3570 phase-3 review): nextest runs
    // tests in parallel inside this process, so swapping the hook would
    // swallow concurrent panics' output and the take/restore pair can
    // interleave between threads. `catch_unwind` alone silences the panic
    // message; the payloads are asserted below, and a concurrent test's own
    // output stays untouched.
    //
    // Direction 1 — a code invented in the document (99, no constant).
    let invented = std::panic::catch_unwind(|| {
        assert_exit_codes_match(&[0, 2, 3], &[0, 2, 99], "negative control");
    });
    // Direction 2 — a real-style constant the document never names (70).
    let undocumented = std::panic::catch_unwind(|| {
        assert_exit_codes_match(&[0, 70], &[0], "negative control");
    });

    for (outcome, synthetic) in [(invented, "99"), (undocumented, "70")] {
        let payload = match outcome {
            Err(payload) => payload,
            Ok(()) => panic!("the synthetic code {synthetic} must fail the comparison"),
        };
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        assert!(
            message.contains(synthetic),
            "the failure must name the synthetic code {synthetic}, got: {message}"
        );
    }

    // The positive path stays green through the very same helper.
    let derived = derived_exit_constants();
    let documented = matrix_doc_exit_codes(MATRIX_DOC);
    assert_exit_codes_match(&derived, &documented, "error-classification-matrix.md");
}

/// The parser itself must be fail-closed (R3-001): a declaration line that
/// names an EXIT constant but does not match `pub const EXIT_<NAME>: u8 =`
/// must FAIL LOUDLY, never slip out of the derived set. The RED state of this
/// control was the pre-fix `continue` on the `split_once` miss, which silently
/// skipped such a line and let a future undocumented constant pass both
/// document scopes. The real `error.rs` always parses, so this drives the
/// synthetic source through the same loop.
#[test]
fn a_malformed_exit_declaration_fails_the_derivation_instead_of_being_skipped() {
    let source = concat!(
        "pub const EXIT_SUCCESS: u8 = 0;\n",
        "pub const EXIT_HIDDEN: u8;\n", // missing the value
        "pub const EXIT_GOOD: u8 = 42;\n",
    );
    let outcome = std::panic::catch_unwind(|| parse_exit_constants(source));
    let message = match outcome {
        Err(payload) => payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
        Ok(codes) => panic!("a malformed declaration must fail the derivation, got {codes:?}"),
    };
    assert!(
        message.contains("EXIT_HIDDEN"),
        "the failure must name the skipped declaration, got: {message}"
    );

    // The well-formed prefix of the same source still derives cleanly.
    assert_eq!(
        parse_exit_constants("pub const EXIT_SUCCESS: u8 = 0;\npub const EXIT_GOOD: u8 = 42;\n"),
        vec![0, 42],
    );
}
