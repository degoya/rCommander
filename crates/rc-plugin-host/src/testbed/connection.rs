//! What a connection's test bed has beside a file system's (RC-130-09): the imports `connection`,
//! `http` and `http-streams`, and bodies that call them. The bed is
//! [`super::filesystem::FilesystemBed::connection`].

use super::{inventory::HTTP_RET, ok_unit};

pub const WORLD: &str = "connection-plugin";
/// Where `connection.field` writes its `option<string>`.
const FIELD_RET: u32 = super::filesystem::ASK_RET;

/// The imports of the world a file system lacks, with their core signatures.
pub(super) fn imports(version: &str) -> String {
    format!(
        "(import \"rcommander:plugin/connection@{version}\" \"field\" (func $field (param i32 i32 i32)))\n\
         (import \"rcommander:plugin/http@{version}\" \"request\" \
          (func $request (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))\n\
         (import \"rcommander:plugin/http-streams@{version}\" \"send\" \
          (func $send (param i32 i32 i32 i32 i32 i32 i32 i64 i64 i32)))\n\
         (import \"rcommander:plugin/http-streams@{version}\" \"receive\" \
          (func $receive (param i32 i32 i32 i32 i32 i64 i32)))\n"
    )
}

/// `connection.field(name)`; a trap when the answer has another length than `expected`.
pub fn field(name: (u32, u32), expected: Option<u32>) -> String {
    let wrong = match expected {
        Some(length) => format!(
            "(i32.or (i32.eqz (i32.load8_u (i32.const {FIELD_RET}))) \
             (i32.ne (i32.load (i32.const {})) (i32.const {length})))",
            FIELD_RET + 8
        ),
        None => format!("(i32.load8_u (i32.const {FIELD_RET}))"),
    };
    format!(
        "(call $field (i32.const {}) (i32.const {}) (i32.const {FIELD_RET}))\n\
         (if {wrong} (then unreachable))\n",
        name.0, name.1
    )
}

/// A trap unless the answer at [`HTTP_RET`] is one with `status`.
fn answered(status: u16) -> String {
    format!(
        "(if (i32.or (i32.load8_u (i32.const {HTTP_RET})) \
         (i32.ne (i32.load16_u (i32.const {})) (i32.const {status}))) (then unreachable))\n{}",
        HTTP_RET + 4,
        ok_unit()
    )
}

/// `write` sending the first `length` bytes of its source to `url`; a trap unless that is a 200.
pub fn send(method: (u32, u32), url: (u32, u32), length: u64) -> String {
    format!(
        "(call $send (i32.const {}) (i32.const {}) (i32.const {}) (i32.const {}) (i32.const 0) \
         (i32.const 0) (local.get 3) (i64.const 0) (i64.const {length}) (i32.const {HTTP_RET}))\n{}",
        method.0,
        method.1,
        url.0,
        url.1,
        answered(200)
    )
}

/// `read` receiving at most `length` bytes of `url` into its sink; a trap unless that is a 200.
pub fn receive(url: (u32, u32), length: u64) -> String {
    format!(
        "(call $receive (i32.const {}) (i32.const {}) (i32.const 0) (i32.const 0) (local.get 5) \
         (i64.const {length}) (i32.const {HTTP_RET}))\n{}",
        url.0,
        url.1,
        answered(200)
    )
}

/// Puts `body` where [`super::inventory::echo_answer`] looks for an answer: words of the plugin's.
pub fn as_answer(body: (u32, u32)) -> String {
    format!(
        "(i32.store8 (i32.const {HTTP_RET}) (i32.const 0))\n\
         (i32.store (i32.const {}) (i32.const {}))\n(i32.store (i32.const {}) (i32.const {}))\n",
        HTTP_RET + 16,
        body.0,
        HTTP_RET + 20,
        body.1
    )
}
