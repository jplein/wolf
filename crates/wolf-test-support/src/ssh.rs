//! The text of a stand-in for `ssh`, which a test points `WOLF_SSH_BIN` at.

/// A `/bin/sh` stand-in for `ssh`: it runs `before` with `ssh`'s arguments, then skips every
/// option up to `--`, `-S` and `-o` with their values, sets `machine` to the next word and
/// leaves the remote command as `$*`, then runs `after`, which decides what the call does.
///
/// It follows the arguments `wolf_core::session::remote`'s `channel` passes, which end their
/// options with `--`, so a change there is a change here, and every consumer's stand-in follows.
#[must_use]
pub fn ssh_stand_in(before: &str, after: &str) -> String {
    format!(
        "#!/bin/sh\n\
         {before}\
         while [ \"$#\" -gt 0 ]; do\n\
         case \"$1\" in\n\
         --) shift; break ;;\n\
         -S|-o) shift 2 ;;\n\
         -*) shift ;;\n\
         *) break ;;\n\
         esac\n\
         done\n\
         machine=$1\n\
         shift\n\
         {after}"
    )
}
