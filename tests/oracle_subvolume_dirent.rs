//! The dirent naming a subvolume's root is found in any fixtures build, and a
//! set of dirents without exactly one is refused (#922). A dirent's offset is
//! a hash seeded per filesystem, so it differs from build to build.

use crate::common::{fixture, subvolume_dirent};

/// Subvolume 2 in subvolume 1, as the value's first two words hold it.
const SECOND_IN_FIRST: [u8; 8] = [2, 0, 0, 0, 1, 0, 0, 0];

#[test]
fn the_dirent_naming_a_subvolume_root_is_found_in_this_fixtures_build() {
    let dirents = subvolume_dirent::dirents(&fixture("kernel-rootsnap.img"));
    let found = subvolume_dirent::naming(&dirents, 2, 1).unwrap();
    assert_eq!(found.value[..8], SECOND_IN_FIRST, "at {}", found.pos);
}

#[test]
fn an_image_with_no_dirent_naming_the_subvolume_is_refused() {
    let dirents = subvolume_dirent::dirents(&fixture("default.img"));
    assert!(
        !dirents.is_empty(),
        "default.img has dirents to look through"
    );
    let refused = subvolume_dirent::naming(&dirents, 2, 1).unwrap_err();
    assert_eq!(refused, "no dirent names subvolume 2 in subvolume 1");
}

#[test]
fn two_dirents_naming_one_subvolume_are_refused() {
    let mut dirents = subvolume_dirent::dirents(&fixture("kernel-rootsnap.img"));
    let mut second = dirents
        .iter()
        .find(|k| k.value.get(..8) == Some(&SECOND_IN_FIRST[..]))
        .expect("kernel-rootsnap.img has a dirent naming subvolume 2")
        .clone();
    second.pos.offset += 1;
    let second_at = second.pos.to_string();
    dirents.push(second);
    let refused = subvolume_dirent::naming(&dirents, 2, 1).unwrap_err();
    assert!(
        refused.starts_with("2 dirents name subvolume 2 in subvolume 1: ")
            && refused.contains(&second_at),
        "{refused}"
    );
}
