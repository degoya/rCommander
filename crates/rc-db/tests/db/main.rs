//! The database's integration tests, one binary for both so a run links rc-db once (RC-120-36,
//! as rc-ops did in RC-080-49): each module was a test binary of its own. A test's name is its
//! module and its function, e.g. `cargo nextest run -p rc-db --test db migration_checksums::`.
//! Each test opens its database in a temporary directory of its own and sets no environment
//! variable, so they share a process under `cargo test` too.

mod migration_checksums;
mod secret_columns;
