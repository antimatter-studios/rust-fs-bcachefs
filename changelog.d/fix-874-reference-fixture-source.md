### Fixed
- The checker accepts format version 1.40 in use and counts `inline_data_v2` as inline data, as the newest reference writes and accepts it (#956, #959, #969).
- The superblock edit tables follow the version of the image the reference made, and the never-started minimum version is 0.14 as the newest reference judges it (#956).
- The allocation oracle tests take their starting keys from `aged`, where the newest reference leaves them (#960).
- The inode field tests accept the newest reference's per-inode options, wording and lister flag bits (#963).
- The CLI stat test reads the ISO 8601 superblock timestamp the newest reference prints (#974).
- Journal replay uses the last root a flush entry records for a btree, so an unclean image's file that only the newer root holds reads back.
- The CLI stat oracle compares lister inodes as strings (above 2^53 awk compares them numerically), and the waiting-bucket oracle selects a bucket whose need_discard flag is set (#960).
