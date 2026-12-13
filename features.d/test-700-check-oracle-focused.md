## Checking

| `fsck.bcachefs` on a need_discard key whose type is not a set: a whiteout, an error key or the unnamed type 40 at a waiting bucket's position is accepted, as the reference checker accepts it; a deleted key, a cookie or any other type is still reported | Supported | Unreleased (#829) | #700 | `check_oracle.rs` (`both_checkers_agree_on_a_need_discard_key_gone_or_changed_type`, guest job `check-oracle-focused`) |
