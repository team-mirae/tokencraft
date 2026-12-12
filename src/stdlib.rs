//! The standard library, written in tokencraft and carried inside the command, so a release is
//! one file and `(use @std.arena)` needs no path. A file given on the command line with the same
//! module name takes the place of the built-in one.

pub const MODULES: &[(&str, &str)] = &[
    ("std/arena.tc", include_str!("../std/arena.tc")),
    ("std/vec.tc", include_str!("../std/vec.tc")),
    ("std/list.tc", include_str!("../std/list.tc")),
    ("std/map.tc", include_str!("../std/map.tc")),
    ("std/sha2.tc", include_str!("../std/sha2.tc")),
    ("std/sha3.tc", include_str!("../std/sha3.tc")),
    ("std/hmac.tc", include_str!("../std/hmac.tc")),
    ("std/hkdf.tc", include_str!("../std/hkdf.tc")),
    ("std/aes.tc", include_str!("../std/aes.tc")),
    ("std/mlkem.tc", include_str!("../std/mlkem.tc")),
    ("std/bigint.tc", include_str!("../std/bigint.tc")),
    ("std/rsa.tc", include_str!("../std/rsa.tc")),
    ("std/chacha.tc", include_str!("../std/chacha.tc")),
    ("std/x25519.tc", include_str!("../std/x25519.tc")),
    ("std/ed25519.tc", include_str!("../std/ed25519.tc")),
    ("std/mldsa.tc", include_str!("../std/mldsa.tc")),
];
