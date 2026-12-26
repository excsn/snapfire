pub mod call;
pub mod check;
pub mod cache;
pub mod contract;
pub mod fetch;
pub mod http;
pub mod interceptor;
pub mod json_schema;
mod limits;
pub mod openapi;
pub mod options;
#[cfg(feature = "grpc")]
pub mod proto;
#[cfg(feature = "grpc")]
pub mod grpc;
#[cfg(feature = "graphql")]
pub mod graphql;
mod absent;
pub mod registry;
pub mod rust;
pub mod transport;
pub mod typescript;

pub use call::{Call, Credentials, NoCredentials};
pub use check::{last_of_each_repeated, last_of_repeated, type_checks, ContractError};
pub use cache::{DataCache, DataCacheError};
pub use contract::{Bound, Contract, Field, Finite, Freshness, Limits, Method, Scope, Service, TextFormat, Type, TypeDef, TypedElement, Types, Variant};
pub use json_schema::import_json_schema;
pub use http::{kind_for_status, Route};
#[cfg(feature = "http")]
pub use http::{HttpTransport, HTTP_TIMEOUT, HTTP_USER_AGENT};
pub use openapi::{import, ImportError, Imported};
pub use options::{TransportError, TransportOptions};
#[cfg(feature = "grpc")]
pub use proto::{fsr_proto_include, import_proto, import_proto_source, GrpcMethod, ImportedProto, FSR_PROTO, FSR_PROTO_NAME};
#[cfg(feature = "grpc")]
pub use grpc::GrpcTransport;
#[cfg(feature = "graphql")]
pub use graphql::{import_graphql, GraphqlOperation, GraphqlTransport, ImportedGraphql};
#[cfg(not(feature = "grpc"))]
pub use absent::{import_proto, GrpcTransport, ImportedProto};
#[cfg(not(feature = "graphql"))]
pub use absent::{import_graphql, GraphqlTransport, ImportedGraphql};
pub use interceptor::{
  CredentialInterceptor, IdentityInterceptor, Interceptor, Next, Refresher, TraceInterceptor, EXPIRY_MARGIN_SECS,
};
pub use registry::{Services, ServicesBuilder};
pub use rust::{define_once, linked_contract, Caller, ContractType, DeclaredService, CONTRACT_OUT, LINKED};
#[doc(hidden)]
pub use rust::__linkme;
pub use transport::{LocalTransport, MockTransport, Recorded, Recording, Transport};

/// Whether this build imports `.proto` contracts and calls them over gRPC: the `grpc` feature.
pub const GRPC: bool = cfg!(feature = "grpc");

/// Whether this build imports `.graphql` contracts and calls them: the `graphql` feature.
pub const GRAPHQL: bool = cfg!(feature = "graphql");
