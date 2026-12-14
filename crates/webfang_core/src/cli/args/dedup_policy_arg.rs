//! The `--dedup-query-policy` clap arg (#3185), split out of `crawler_args.rs`
//! (file-size ratchet). The closed value set comes from the domain type, so the
//! CLI cannot drift from the identity it selects.

use crate::domain::url_validation::DedupQueryPolicy;

/// Build the arg: an additive flag whose values are exactly the identity
/// variants, defaulting to the pre-slice one.
pub(super) fn dedup_query_policy_arg() -> clap::Arg {
    clap::Arg::new("dedup_query_policy")
        .long("dedup-query-policy")
        .value_name("POLICY")
        .value_parser(clap::builder::PossibleValuesParser::new(
            DedupQueryPolicy::ALL.map(DedupQueryPolicy::as_str),
        ))
        .default_value(DedupQueryPolicy::DROP_LABEL)
        .help_heading("Crawler Settings")
        .help(concat!(
            "Dedup identity: `drop` (default) treats /list?page=1 and /list?page=2 as one ",
            "page; `keep` treats them as two pages, and changes the record-store keys",
        ))
        .long_help(concat!(
            "Which query policy the RUN's single dedup identity uses.\n\n",
            "`drop` (default) removes the query string, so /list?page=1 and /list?page=2 ",
            "are the same document: one is fetched, the other is reported as collapsed. ",
            "This is the pre-existing behaviour and its keys are byte-identical to ",
            "earlier releases.\n\n",
            "`keep` leaves the query string in the identity, so each variant is its own ",
            "page. It changes the keys written to the record store, so a resumed run ",
            "reports the policy change (and how many stored records can no longer match) ",
            "before it drives anything.",
        ))
}
