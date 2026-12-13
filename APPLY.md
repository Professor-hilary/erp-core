# Fix missing manufacturing report DTOs

Replace `src/models/reports.rs` with the file in this archive (or append the three structs at the end).

Repo and services already `use crate::models::reports::*`, so once the types exist the E0412 errors clear.

```bash
tar xzf fix_mfg_dtos.tar.gz
# merges src/models/reports.rs
cargo build
```
