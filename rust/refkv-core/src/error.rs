//! Why the core gives no result: one error type for the parsers, the rules, the run and store
//! pipeline and the seal (d-v-b/refkv#459, step 2a). A host maps it by its variant, never by its
//! message: a rejection of the input (`Rejected`, `Budget`, `OutOfScope`) is the host's rejection
//! (Python's `refkv.zarrify.Rejected`, the CLI's status 3, the JS host's `ImageError`), and a
//! failure of refkv's on an input it accepted (`Failed`, `Internal`) is the host's failure
//! (Python's `refkv.zarrify.Failed`, the CLI's status 1, a plain `Error` in JS).
//!
//! A rejection's message is an output (the manifests, and each format's table of the inputs it
//! rejects, `formats/<p>/conformance/rejects.json`): each variant holds its whole message, as
//! hosts print it, so that a message given context (`Error::context`) keeps both its words and its
//! variant.


use std::fmt;

/// Why the core gives no result.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The input breaks a rule of its profile: the message is the rejection's.
    Rejected(String),
    /// The input passes a limit of refkv's budget or its profile's (of elements, reads, depth
    /// ...): a rejection, its message `budget: ... (limit "<name>")`, and the name of the limit,
    /// which a caller raises (`crate::limits::Limits`) to read the input in full.
    Budget(String, &'static str),
    /// The input names a file outside its scope (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    /// **Scope**): a rejection, its message `out of scope: the input names the file "<key>"`.
    OutOfScope { key: String },
    /// refkv cannot write an output of an input it accepted, through no bug of its own: a payload
    /// over the limit only with its checksums (spec/zarrify.md §1.2
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), or a response the host
    /// gives that does not match its request (bytes of the wrong length, a range not answered).
    Failed(String),
    /// A bug of refkv's, never the input's fault: a broken invariant, or a host's misuse of the
    /// core. Its message is mostly `internal: ...`.
    Internal(String),
}

/// A result of the core.
pub type Res<T> = Result<T, Error>;

impl Error {
    /// A rejection of the input, `message` its words.
    pub fn rejected(message: impl Into<String>) -> Error {
        Error::Rejected(message.into())
    }
    /// The limit `limit` passed (`crate::limits::names`: refkv's own, or a profile's
    /// `<profile>.<name>`): `budget: <what> (limit "<limit>")`, which the caller reads the input
    /// past by raising that limit. Every budget names its limit: a bound no caller may raise is a
    /// rejection.
    pub fn over(limit: &'static str, what: impl fmt::Display) -> Error {
        Error::Budget(format!("budget: {what} (limit \"{limit}\")"), limit)
    }
    /// MIGRATION (removed before the branch is done): a budget that names no limit yet.
    #[deprecated(note = "name the limit: Error::over")]
    pub fn budget(what: impl fmt::Display) -> Error {
        Error::Budget(format!("budget: {what}"), "unnamed")
    }
    /// The limit a caller may raise to read past this error: a `Budget`'s.
    pub fn limit(&self) -> Option<&'static str> {
        match self {
            Error::Budget(_, limit) => Some(*limit),
            _ => None,
        }
    }
    /// A bug of refkv's: `internal: <what>`.
    pub fn internal(what: impl fmt::Display) -> Error {
        Error::Internal(format!("internal: {what}"))
    }
    /// Whether the error rejects the input, rather than being a failure of refkv's.
    pub fn is_rejection(&self) -> bool {
        matches!(self, Error::Rejected(_) | Error::Budget(..) | Error::OutOfScope { .. })
    }
    /// The same error, its message rewritten by `f` (a context put before it, such as the file it
    /// is about): its variant is kept. An `OutOfScope`, whose message names its file already, is
    /// kept as it is.
    pub fn context(self, f: impl FnOnce(&str) -> String) -> Error {
        match self {
            Error::Rejected(m) => Error::Rejected(f(&m)),
            Error::Budget(m, limit) => Error::Budget(f(&m), limit),
            Error::Failed(m) => Error::Failed(f(&m)),
            Error::Internal(m) => Error::Internal(f(&m)),
            e @ Error::OutOfScope { .. } => e,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Rejected(m) | Error::Budget(m, _) | Error::Failed(m) | Error::Internal(m) => f.write_str(m),
            Error::OutOfScope { key } => write!(f, "out of scope: the input names the file \"{key}\""),
        }
    }
}

impl std::error::Error for Error {}

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_keeps_its_words_its_variant_and_its_limit_through_context() {
        let cases = [
            (Error::rejected("a short file"), "a short file", true),
            (Error::over("rows", "more than 9 chunk map entries"), "budget: more than 9 chunk map entries (limit \"rows\")", true),
            (Error::OutOfScope { key: "a/b.raw".into() }, "out of scope: the input names the file \"a/b.raw\"", true),
            (Error::Failed("a payload over the limit".into()), "a payload over the limit", false),
            (Error::internal("no IR"), "internal: no IR", false),
        ];
        for (e, message, rejection) in cases {
            assert_eq!((e.to_string(), e.is_rejection()), (message.to_string(), rejection));
            let put = e.clone().context(|m| format!("its MP4 file: {m}"));
            assert_eq!(std::mem::discriminant(&put), std::mem::discriminant(&e));
            let want = if matches!(e, Error::OutOfScope { .. }) { message.to_string() } else { format!("its MP4 file: {message}") };
            assert_eq!(put.to_string(), want);
            assert_eq!(put.limit(), e.limit());
        }
    }
}
