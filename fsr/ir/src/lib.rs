//! The IR: the form a loader or action body takes once the build has read it,
//! and the interpreter that runs it.

pub mod ast;
pub mod bind;
pub mod catalog;
pub mod compiled;
pub mod ext;
pub mod host;
pub mod identity;
pub mod interp;
pub mod intl_data;
pub mod jsmath;
pub mod jsregex;
pub mod locales;
pub mod native;
pub mod prepared;
pub mod std;
pub mod render;
pub mod replay;
pub mod sexpr;
mod shadow;

pub use ast::{
  ArithOp, Body, Builtin, CompareOp, Component, Entry, Expr, Lit, Owner, LogicOp, ScopedStyle, ShadowMode, ShadowRoot, Stmt, Tmpl, body_free_vars, body_params_read, body_reads_ambient, body_reads_request, body_visit};
pub use shadow::ShadowRootError;
pub use bind::{rendered_nodes, IrAction, IrEvaluator, IrMeta, IrPaths, IrSource, IrStore};
pub use catalog::Catalogs;
pub use identity::function_fingerprint;
pub use ext::{reads_request, standard_reach, Ambient, Extension, Extensions, Field, Member, Reach, Signature, Ty, STANDARD};
pub use interp::{Clock, Closures, Derive, Fail, Interpreter, Outcome, Prepared};
pub use interp::caught;
pub use prepared::PreparedBody;
pub use render::{Frameworks, HandlerRef, ReactMajor, SvelteMajor, VueMajor};
pub use snapfire_fsr_core::{is_place_name, on_a_parse_stack, on_enough_stack, Place};
pub use snapfire_fsr_core::ext::{FETCH_METHOD, FETCH_SERVICE};
pub use snapfire_fsr_runtime::NOTICE_KEY;
