//! Where an application keeps its vendor tree, import map and declarations.

use std::path::Path;

use crate::BuildError;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Layout {
  /// Directory the runtime modules land in, relative to the app.
  pub vendor: String,
  /// URL prefix the vendor directory is served from.
  pub base: String,
  /// The import map file, relative to the app.
  pub importmap: String,
  /// Directory the declarations land in, relative to the app.
  pub types: String,
}

impl Default for Layout {
  fn default() -> Self {
    Self { vendor: "vendor".to_owned(), base: "/static/js/vendor".to_owned(), importmap: "importmap.json".to_owned(), types: "types".to_owned() }
  }
}

impl Layout {
  /// The layout for `app`, its `[site]` read from the configuration beside it.
  pub fn of(app: &Path) -> Result<Self, BuildError> {
    Self::of_site(app, crate::site_beside(app).as_ref())
  }

  /// The layout for `app` taken as `site`: a site serves its vendor tree under
  /// its own prefix, so `fsr add` writes URLs the site answers.
  pub fn of_site(_app: &Path, site: Option<&crate::SiteOptions>) -> Result<Self, BuildError> {
    Ok(Self { base: crate::vendor_base(site), ..Self::default() })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_sites_vendor_tree_is_served_under_its_prefix() {
    let dir = snapfire_fsr_test_internal::scratch_root();
    let site = crate::SiteOptions { name: "billing".to_owned(), at: "/billing".to_owned(), shell: None };

    assert_eq!(Layout::of_site(&dir, None).unwrap(), Layout::default());
    assert_eq!(Layout::of_site(&dir, Some(&site)).unwrap().base, "/billing/static/js/vendor");
  }
}
