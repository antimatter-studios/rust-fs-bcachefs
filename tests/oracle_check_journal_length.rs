//! Black-box verdicts on the length retained in
//! data/journal-length-262-reference.txt. Those on the version are the newest
//! reference's, which refuses what 1.39.7 accepted (#921, docs/clean-room.md).
use crate::common;
use crate::common::journal_length;

use fs_bcachefs::check::check;
use fs_core::FileDevice;

#[test]
fn oversized_stale_journal_entries_are_reported() {
    let dir = common::ScratchDir::new("journal-length");
    for (oversized, unknown_version) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let img = dir.join(format!("{oversized}-{unknown_version}.img"));
        common::copy_sparse(common::fixture("aged-unclean.img"), &img);
        journal_length::plant(&img, oversized, unknown_version);
        let r = check(&FileDevice::open(&img).unwrap()).unwrap();
        assert_eq!(
            r.clean(),
            !(oversized || unknown_version),
            "oversized {oversized}, unknown version {unknown_version}: {:?}",
            r.problems
        );
        if unknown_version && !oversized {
            assert!(
                r.problems
                    .iter()
                    .any(|p| p.kind == "journal"
                        && p.detail.contains("unknown journal entry version")),
                "{:?}",
                r.problems
            );
        }
        if oversized {
            assert!(
                r.problems.iter().any(|p| p.kind == "journal"
                    && p.detail.contains("jset_past_bucket_end")
                    && p.detail.contains("34359738416")),
                "{:?}",
                r.problems
            );
        }
    }
}
