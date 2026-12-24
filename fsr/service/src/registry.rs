use std::sync::Arc;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::{CachePolicy, FailureKind, Identity, ServiceCaller, ServiceError, ServiceHandle, Tags};

use crate::cache::{Continuation, DataCache, DataCacheError};
use crate::call::{Call, Credentials, NoCredentials};
use crate::contract::Contract;
use crate::interceptor::{Chain, Interceptor, Next};
use crate::transport::Transport;

/// Named clients over pooled transports behind one seam. The contract is the
/// artifact from SERVICES.md section 2, read as data rather than generated in.
pub struct Services {
  contract: Arc<Contract>,
  chains: IndexMap<String, Arc<Chain>>,
  default_chain: Option<Arc<Chain>>,
  data_cache: Option<DataCache>,
  tags: Tags,
}

pub struct ServicesBuilder {
  contract: Contract,
  interceptors: Vec<Arc<dyn Interceptor>>,
  transports: IndexMap<String, Arc<dyn Transport>>,
  default_transport: Option<Arc<dyn Transport>>,
  check_responses: bool,
  data_capacity: Option<u64>,
  tags: Tags,
}

impl Default for ServicesBuilder {
  fn default() -> Self {
    Self {
      contract: Contract::default(),
      interceptors: Vec::new(),
      transports: IndexMap::new(),
      default_transport: None,
      check_responses: true,
      data_capacity: None,
      tags: Tags::new(),
    }
  }
}

impl Services {
  pub fn builder() -> ServicesBuilder {
    ServicesBuilder::default()
  }

  pub fn contract(&self) -> &Contract {
    &self.contract
  }

  /// Binds the layer to one request. The edge calls this with the session's
  /// identity and token custody; what comes back is safe to hand to
  /// application code because it only calls.
  pub fn bind(
    self: &Arc<Self>,
    identity: Option<Identity>,
    credentials: Arc<dyn Credentials>,
  ) -> ServiceHandle {
    self.bind_with_taints(identity, credentials, snapfire_fsr_core::ext::Taints::default())
  }

  /// [`Self::bind`], marking in `taints` every string an answer holds under a field the contract marks server only. Every answer passes here, a cached one included.
  pub fn bind_with_taints(
    self: &Arc<Self>,
    identity: Option<Identity>,
    credentials: Arc<dyn Credentials>,
    taints: snapfire_fsr_core::ext::Taints,
  ) -> ServiceHandle {
    ServiceHandle::new(Arc::new(BoundServices {
      services: self.clone(),
      identity,
      credentials,
      request: crate::call::next_request(),
      taints,
    }))
  }

  pub fn bind_anonymous(self: &Arc<Self>) -> ServiceHandle {
    self.bind(None, Arc::new(NoCredentials))
  }

  fn chain_for(&self, service: &str) -> Option<&Arc<Chain>> {
    self.chains.get(service).or(self.default_chain.as_ref())
  }

  /// The data cache, when the builder asked for one and the contract declares
  /// a cached method.
  pub fn data_cache(&self) -> Option<&DataCache> {
    self.data_cache.as_ref()
  }

  /// The registry the data cache reads its tag generations from and a `writes` method moves.
  pub fn tags(&self) -> &Tags {
    &self.tags
  }

  /// The policy the data cache answers a method under; `None` without a data cache or for a method it never answers.
  pub fn cache_policy(&self, service: &str, method: &str) -> Option<&CachePolicy> {
    self.data_cache.as_ref()?.policy(service, method)
  }

  /// Moves the named tags on, dropping every memo entry under them.
  pub fn invalidate_tags<I, S>(&self, tags: I)
  where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
  {
    self.tags.invalidate(tags);
  }
}

impl ServicesBuilder {
  pub fn contract(mut self, contract: Contract) -> Self {
    self.contract = contract;
    self
  }

  pub fn intercept(mut self, interceptor: Arc<dyn Interceptor>) -> Self {
    self.interceptors.push(interceptor);
    self
  }

  pub fn transport(mut self, service: impl Into<String>, transport: Arc<dyn Transport>) -> Self {
    self.transports.insert(service.into(), transport);
    self
  }

  pub fn default_transport(mut self, transport: Arc<dyn Transport>) -> Self {
    self.default_transport = Some(transport);
    self
  }

  /// Off only when a backend is trusted to honour its own contract and the
  /// check is measurably in the way.
  pub fn check_responses(mut self, check: bool) -> Self {
    self.check_responses = check;
    self
  }

  /// Answers every method whose contract declares `cache` from memory, each
  /// cache bounded by `capacity` entries. The cache sits last in the chain,
  /// so a hit skips nothing an earlier interceptor does and a miss runs the
  /// rest as any call would.
  pub fn data_cache(mut self, capacity: u64) -> Self {
    self.data_capacity = Some(capacity);
    self
  }

  /// The tag registry to share; one of its own otherwise.
  pub fn tags(mut self, tags: Tags) -> Self {
    self.tags = tags;
    self
  }

  pub fn build(self) -> Arc<Services> {
    self.try_build().expect("a contract whose cache policies validate")
  }

  /// `build`, failing on a cache policy the contract's `validate` would refuse.
  pub fn try_build(mut self) -> Result<Arc<Services>, DataCacheError> {
    let contract = Arc::new(self.contract);
    let data_cache = match self.data_capacity {
      Some(capacity) => {
        let cache = DataCache::with_tags(&contract, capacity, self.tags.clone())?;
        if cache.is_empty() {
          None
        } else {
          self.interceptors.push(Arc::new(cache.clone()));
          Some(cache)
        }
      }
      None => None,
    };
    if data_cache.is_none() {
      if let Some(writes) = crate::cache::Writes::of(&contract, self.tags.clone()) {
        self.interceptors.push(Arc::new(writes));
      }
    }
    let index = self.interceptors.len().saturating_sub(1);
    if self.check_responses {
      self.interceptors.push(Arc::new(CheckAnswer { contract: contract.clone() }));
    }
    let chain_over = |transport: Arc<dyn Transport>| {
      Arc::new(Chain { interceptors: self.interceptors.clone(), transport })
    };
    let chains: IndexMap<String, Arc<Chain>> = self.transports.into_iter().map(|(name, t)| (name, chain_over(t))).collect();
    let default_chain = self.default_transport.map(chain_over);
    if let Some(cache) = &data_cache {
      cache.attach(Continuation { chains: chains.clone(), default_chain: default_chain.clone(), index: index + 1 });
    }
    Ok(Arc::new(Services {
      contract,
      chains,
      default_chain,
      data_cache,
      tags: self.tags,
    }))
  }
}

struct BoundServices {
  services: Arc<Services>,
  identity: Option<Identity>,
  credentials: Arc<dyn Credentials>,
  request: u64,
  taints: snapfire_fsr_core::ext::Taints,
}

impl ServiceCaller for BoundServices {
  fn call(
    &self,
    service: &str,
    method: &str,
    args: ValueMap,
  ) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let contract = self.services.contract.clone();
    if let Err(e) = contract.check_call(service, method, &args) {
      let kind = match e {
        crate::check::ContractError::UnknownService(_)
        | crate::check::ContractError::UnknownMethod { .. } => FailureKind::NotFound,
        _ => FailureKind::Invalid,
      };
      let error = ServiceError::new(kind, service, method, e.to_string());
      return Box::pin(async move { Err(error) });
    }

    let Some(chain) = self.services.chain_for(service) else {
      let error = ServiceError::new(
        FailureKind::Unavailable,
        service,
        method,
        format!("no transport bound for `{service}`"),
      );
      return Box::pin(async move { Err(error) });
    };

    let call = Call::new(service, method, args)
      .with_identity(self.identity.clone())
      .with_credentials(self.credentials.clone())
      .with_request(self.request);
    let running = Next::start(chain.clone()).run(call);
    let taints = self.taints.clone();
    let (service, method) = (service.to_owned(), method.to_owned());
    Box::pin(async move {
      let value = running.await?;
      for (text, why) in contract.server_only(&service, &method, &value) {
        taints.mark(&text, &why).map_err(|fail| ServiceError::new(FailureKind::Internal, &service, &method, fail.message))?;
      }
      Ok(value)
    })
  }
}

/// The innermost step of every chain: the transport's answer conformed to the method's return type and checked against it. Every interceptor outside it, the trace and the data cache among them, sees an answer that failed the contract as the failure it is, so the cache keeps only checked answers.
struct CheckAnswer {
  contract: Arc<Contract>,
}

impl Interceptor for CheckAnswer {
  fn call(&self, call: Call, next: Next) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let contract = self.contract.clone();
    let (service, method) = (call.service.clone(), call.method.clone());
    let running = next.run(call);
    Box::pin(async move {
      let mut value = running.await?;
      contract.conform_return(&service, &method, &mut value);
      contract.check_return(&service, &method, &value).map_err(|e| ServiceError::new(FailureKind::Internal, &service, &method, e.to_string()))?;
      Ok(value)
    })
  }
}
