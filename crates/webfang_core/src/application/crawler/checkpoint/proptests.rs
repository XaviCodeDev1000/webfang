//! Property tests for checkpoint persistence, relocated verbatim from
//! `tests.rs` (merge-forward of refs/ronda14/main, PR #3188).

use super::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[cfg_attr(miri, ignore)]
    #[test]
    fn prop_roundtrip_save_load(state in arb_checkpoint()) {
        let (_tmp, path, store) = saved_checkpoint(&state);
        let loaded = store.load(&path).unwrap();
        prop_assert_eq!(state, loaded);
    }

    #[cfg_attr(miri, ignore)]
    #[test]
    fn prop_corruption_tamper_crc32(
        state in arb_checkpoint(),
        xor_byte in 1u8..=255,
        crc_offset in 0u8..4,
    ) {
        let (_tmp, path, store) = saved_checkpoint(&state);

        let mut data = fs::read(&path).unwrap();
        data[crc_offset as usize] ^= xor_byte;
        fs::write(&path, &data).unwrap();

        prop_assert!(store.load(&path).is_none());
    }
}
