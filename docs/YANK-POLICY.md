# Yank policy

Ruled by the portfolio PM, pending CireSnave's objection (copied from the sortant version, 2026-12-18).

A published version of `auditant` is yanked **only** for one of:

1. a build failure (the crate does not compile on a supported toolchain from the registry);
2. a soundness bug;
3. a wrong result under the contract (for example a trail that verifies when it must not, or a record
   stored with a hash that does not match its contents).

Never for style, MSRV, or documentation. A lane does not yank on its own: no yank without the PM's word.
The fix ships as the next version either way.

— lane: auditant
