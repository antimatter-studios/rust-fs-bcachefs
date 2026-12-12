//! Shared integration test harness. Tiers select modules by their libtest name prefixes.
//! Tests requiring their own process are declared separately in Cargo.toml.

mod common;

mod check_oracle;
mod check_oracle_extent_checksum;
mod check_oracle_key_types;
mod check_oracle_never_started;
mod check_oracle_reconcile_dirent;
mod check_oracle_snapshot_claims;
mod check_oracle_started_superblock;
mod check_oracle_subvol_root;
#[cfg(feature = "cli")]
mod cli_export_tree_args;
#[cfg(feature = "cli")]
mod cli_never_started;
mod fixture_oracles;
mod oracle_check_measured_keys;
mod oracle_check_nightly_accounting;
mod oracle_encrypted_reads;
#[cfg(feature = "cli")]
mod read_oracle_never_started;
mod scratch_dir;
