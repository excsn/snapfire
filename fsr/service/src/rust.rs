//! A service written in Rust: the `#[service]` attribute in
//! `snapfire_fsr_macros` writes a `Transport` for the marked `impl` and a
//! `DeclaredService` whose contract the host merges at boot. The types the
//! signatures name project onto the contract through `ContractType`, so the
//! compiler resolves each one rather than a table of names.

use snapfire_fsr_core::ValueMap;
use snapfire_fsr_runtime::{FailureKind, Identity, ServiceError};

use crate::call::Call;
use crate::contract::Contract;

pub use snapfire_fsr_core::record::{define_once, ContractType};

/// A type whose contract the `#[service]` attribute wrote. `NAME` is the
/// service name, the type's name in snake case.
pub trait DeclaredService {
  const NAME: &'static str;

  fn contract() -> Contract;
}

#[doc(hidden)]
pub use linkme as __linkme;

/// The contract of every `#[service]` linked into this binary. The attribute
/// adds its type's `contract` here, so a build can ask the binary for them.
#[linkme::distributed_slice]
pub static LINKED: [fn() -> Contract];

/// Set to a path, a binary linking this crate writes [`linked_contract`]
/// there as JSON before `main` runs and exits: 0 when it was written, 1 with
/// the reason on stderr when it was not.
pub const CONTRACT_OUT: &str = "FSR_CONTRACT_OUT";

/// Every linked service's contract in one, its services in name order. Two
/// services under one name, or one type name defined two ways, is refused.
pub fn linked_contract() -> Result<Contract, crate::ContractError> {
  let mut contracts: Vec<Contract> = LINKED.iter().map(|contract| contract()).collect();
  contracts.sort_by(|a, b| a.services.keys().next().cmp(&b.services.keys().next()));
  let mut linked = Contract::new();
  for contract in contracts {
    let file = contract.services.keys().next().cloned().unwrap_or_default();
    for name in contract.services.keys() {
      if linked.services.contains_key(name) {
        return Err(crate::ContractError::DuplicateService { name: name.clone(), file });
      }
    }
    linked.adopt(contract, &file)?;
  }
  Ok(linked)
}

#[ctor::ctor(unsafe)]
fn write_linked_contract_when_asked() {
  let Some(out) = std::env::var_os(CONTRACT_OUT) else { return };
  let written = std::panic::catch_unwind(linked_contract)
    .map_err(|panic| panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_else(|| "a contract panicked".to_owned()))
    .and_then(|linked| linked.map_err(|e| e.to_string()))
    .and_then(|contract| serde_json::to_string(&contract).map_err(|e| e.to_string()))
    .and_then(|json| std::fs::write(&out, json).map_err(|e| format!("{}: {e}", std::path::Path::new(&out).display())));
  match written {
    Ok(()) => std::process::exit(0),
    Err(why) => {
      eprintln!("the linked services' contract: {why}");
      std::process::exit(1);
    }
  }
}


/// Who called a `#[service]` method, as the call carries it: the identity
/// the session resolved, `None` for an anonymous visitor, plus the metadata
/// the interceptors added. A method takes it as a parameter typed `Caller`,
/// filled from the call rather than from the arguments and absent from the
/// contract. The call's credentials stay in the transport.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Caller {
  pub service: String,
  pub method: String,
  pub identity: Option<Identity>,
  pub metadata: ValueMap,
}

impl Caller {
  pub fn of(call: &Call) -> Self {
    Self {
      service: call.service.clone(),
      method: call.method.clone(),
      identity: call.identity.clone(),
      metadata: call.metadata.clone(),
    }
  }

  /// The identity; `FailureKind::Unauthorized` naming the method when the
  /// caller is anonymous.
  pub fn require(&self) -> Result<&Identity, ServiceError> {
    self.identity.as_ref().ok_or_else(|| {
      ServiceError::new(FailureKind::Unauthorized, &self.service, &self.method, format!("`{}` needs an identified caller", self.method))
    })
  }
}
