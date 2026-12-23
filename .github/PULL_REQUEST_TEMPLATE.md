## Summary

## Checklist
- [ ] All monetary arithmetic uses `NanoAmount` (`u128`) — zero floating-point math.
- [ ] Highload v3 double-spend invariants preserved (write-ahead `SENDING` barrier intact).
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes.
- [ ] `cargo test --workspace` (including chaos & proptest suites) passes.
