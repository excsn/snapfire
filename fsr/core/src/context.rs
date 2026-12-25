//! The request context a body reads: each field's name, how it is read and its TypeScript type.

use crate::ext::Ty;

/// How a body may read a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
  /// As a value: `locale`.
  Whole,
  /// One key at a time: `session.cart`.
  Key,
  /// Either way: `params` and `params.id`.
  KeyOrWhole,
  /// As a value or by a path under it: `identity` and `identity.subject`.
  WholeOrPath,
  /// Only by calling a method on it: `services.shop.list()`.
  Calls,
}

impl Access {
  /// Whether the field is a value on its own.
  pub fn whole(self) -> bool {
    matches!(self, Access::Whole | Access::KeyOrWhole | Access::WholeOrPath)
  }

  /// Whether the field is read one key at a time.
  pub fn keyed(self) -> bool {
    matches!(self, Access::Key | Access::KeyOrWhole)
  }
}

macro_rules! context_fields {
  ($($variant:ident = $name:literal, $access:ident, $ty:expr, $doc:literal;)*) => {
    /// A field of the request context.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum ContextField {
      $($variant,)*
    }

    impl ContextField {
      /// Every field, in the order the `Ctx` interface declares them.
      pub const ALL: &'static [ContextField] = &[$(ContextField::$variant,)*];

      /// The name a body reads the field by.
      pub fn name(self) -> &'static str {
        match self {
          $(ContextField::$variant => $name,)*
        }
      }

      /// The field `name` names.
      pub fn from_name(name: &str) -> Option<ContextField> {
        match name {
          $($name => Some(ContextField::$variant),)*
          _ => None,
        }
      }

      pub fn access(self) -> Access {
        match self {
          $(ContextField::$variant => Access::$access,)*
        }
      }

      /// The field's type as the `Ctx` interface declares it.
      pub fn ty(self) -> Ty {
        match self {
          $(ContextField::$variant => $ty,)*
        }
      }

      /// The comment the `Ctx` interface carries above the field, empty for a field that has none.
      pub fn doc(self) -> &'static str {
        match self {
          $(ContextField::$variant => $doc,)*
        }
      }
    }
  };
}

const STRING: Ty = Ty::String;

context_fields! {
  Params = "params", KeyOrWhole, Ty::Named("Routes[P]"), "";
  Query = "query", KeyOrWhole, Ty::Record(&STRING), "";
  Path = "path", Whole, Ty::String, "The path this request matched, query excluded, locale prefix included. Empty under an action, whose path is the action endpoint rather than the document's.";
  Session = "session", Key, Ty::Named("Session"), "";
  Identity = "identity", WholeOrPath, Ty::Union(&[Ty::Named("Identity"), Ty::Null]), "";
  Locale = "locale", Whole, Ty::String, "";
  Locales = "locales", Whole, Ty::Array(&STRING), "The locales the application serves, in the order `[locales]` declares them. The same on every request, so a body reading it still prerenders.";
  Host = "host", Whole, Ty::Union(&[Ty::String, Ty::Null]), "The host the request named, when `[server] hosts` lists it; null when it does not, null whenever that key is unset.";
  Origin = "origin", Whole, Ty::Union(&[Ty::String, Ty::Null]), "`document.origin` for this deployment, the scheme and host it is reached over; null when the configuration names none. The same on every request, so a body reading it still prerenders.";
  Address = "address", Whole, Ty::Union(&[Ty::Named("Address"), Ty::Null]), "The navigation's own request when this render is an intercept, null otherwise. A layout the document keeps loads under the document's request, so `params`, `query` and `path` are the document's there and this is the navigation's.";
  Config = "config", Key, Ty::Named("Config"), "`[public]` from the configuration, one field per key, typed from the value written there.";
  Services = "services", Calls, Ty::Named("Services"), "";
  Native = "native", Calls, Ty::Named("Natives"), "The application's own Rust, in this process. A method the build read as `fn` answers a value; an `async fn` answers a promise.";
  Now = "now", Whole, Ty::BigInt, "Milliseconds since the Unix epoch.";
}

/// The members of the `Ctx` interface, one line per field under its comment.
pub fn ctx_members() -> String {
  let mut out = String::new();
  for field in ContextField::ALL {
    if !field.doc().is_empty() {
      out.push_str(&format!("  /** {} */\n", field.doc()));
    }
    out.push_str(&format!("  {}: {};\n", field.name(), field.ty().typescript()));
  }
  out
}
