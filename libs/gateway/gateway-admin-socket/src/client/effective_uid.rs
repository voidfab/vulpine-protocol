//! The caller's effective user id, through one documented `unsafe` call instead of a bare block at every ownership check.

/// The effective user id of this process: what a socket, a folder or a settings file must be owned by to be trusted.
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid has no preconditions, takes no pointers and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt as _;

    #[test]
    fn the_effective_uid_owns_what_this_process_creates() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let owner = std::fs::metadata(dir.path()).expect("its metadata").uid();
        assert_eq!(super::effective_uid(), owner);
    }
}
