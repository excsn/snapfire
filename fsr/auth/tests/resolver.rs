use std::sync::Arc;

use futures::executor::block_on;
use futures_util::future::{ready, BoxFuture};
use parking_lot::Mutex;
use snapfire_fsr_auth::{Auth, AuthError, AuthOutcome, IdentityProvider, Intent, Next, Resolve, Resolver, Start, Step};
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::Identity;
use snapfire_fsr_session::{MemorySessionStore, Opened, SessionConfig, Sessions};

const KEY: &[u8] = b"test-signing-key-32-bytes-long!!";

fn opened() -> Opened {
  block_on(Sessions::new(Arc::new(MemorySessionStore::new(128)), KEY, SessionConfig::default()).open(None))
}

fn creds(user: &str, password: &str) -> ValueMap {
  [("user", user), ("password", password)].iter().map(|(k, v)| ((*k).to_owned(), Value::str((*v).to_owned()))).collect()
}

fn who(subject: &str) -> Identity {
  Identity::new(subject.to_owned(), ValueMap::default())
}

/// Accounts by the issuer subject linked to them, and every question it was asked.
#[derive(Default)]
struct Accounts {
  linked: Mutex<Vec<(String, String)>>,
  asked: Mutex<Vec<(Option<String>, Intent, String, Option<String>)>>,
}

impl Resolver for Accounts {
  fn resolve(&self, resolve: Resolve) -> BoxFuture<'_, Result<Identity, AuthError>> {
    self.asked.lock().push((resolve.method.clone(), resolve.intent, resolve.completed.subject.clone(), resolve.current.as_ref().map(|c| c.subject.clone())));
    let answer = match (resolve.intent, &resolve.current) {
      (Intent::Enrol, Some(current)) if resolve.completed.subject == "mallory" => Err(AuthError::Denied(format!("{} cannot be linked to {}", resolve.completed.subject, current.subject))),
      (Intent::Enrol, Some(current)) => {
        self.linked.lock().push((resolve.completed.subject.clone(), current.subject.clone()));
        Ok(current.clone())
      }
      _ => {
        let linked = self.linked.lock().iter().find(|(issuer, _)| *issuer == resolve.completed.subject).map(|(_, account)| account.clone());
        Ok(who(&linked.unwrap_or_else(|| format!("account-of-{}", resolve.completed.subject))))
      }
    };
    Box::pin(ready(answer))
  }
}

/// An issuer that completes as whoever the answer's `user` names, for a sign-in and an enrol alike.
struct Issuer;

impl IdentityProvider for Issuer {
  fn begin(&self, _start: Start) -> BoxFuture<'_, Result<Next, AuthError>> {
    Box::pin(ready(Ok(Next::Present { kind: "form".to_owned(), data: ValueMap::default(), state: ValueMap::default() })))
  }

  fn advance(&self, params: ValueMap, _state: ValueMap) -> BoxFuture<'_, Result<Next, AuthError>> {
    let subject = match params.get("user") {
      Some(Value::Str(user)) => user.to_string(),
      _ => return Box::pin(ready(Err(AuthError::Invalid("no user".to_owned())))),
    };
    Box::pin(ready(Ok(Next::Complete(AuthOutcome::new(who(&subject), ValueMap::default())))))
  }
}

fn auth(accounts: &Arc<Accounts>) -> Auth {
  Auth::new(Arc::new(Issuer)).with_resolver(accounts.clone())
}

fn sign_in(method: &str) -> Start {
  let mut start = Start::sign_in("/home");
  start.method = Some(method.to_owned());
  start
}

#[test]
fn a_sign_in_keeps_the_identity_the_resolver_answers() {
  let accounts = Arc::new(Accounts::default());
  let auth = auth(&accounts);
  let opened = opened();
  block_on(auth.begin(&opened, sign_in("password"))).unwrap();
  assert_eq!(block_on(auth.advance(&opened, creds("alice", "wonder"))).unwrap(), Step::Complete { to: "/home".to_owned(), signed_in: true });
  assert_eq!(opened.cell.identity().unwrap().subject, "account-of-alice");
  assert_eq!(accounts.asked.lock().as_slice(), [(Some("password".to_owned()), Intent::SignIn, "alice".to_owned(), None)]);
}

#[test]
fn an_enrol_the_resolver_links_keeps_the_signed_in_identity_and_signs_in_by_it_after() {
  let accounts = Arc::new(Accounts::default());
  let auth = auth(&accounts);
  let opened = opened();
  opened.cell.set_identity(Some(who("acct-7")));
  let mut start = Start::enrol("/settings", who("acct-7"));
  start.method = Some("google".to_owned());
  block_on(auth.begin(&opened, start)).unwrap();
  assert_eq!(block_on(auth.advance(&opened, creds("bob", "builder"))).unwrap(), Step::Complete { to: "/settings".to_owned(), signed_in: false });
  assert_eq!(opened.cell.identity().unwrap().subject, "acct-7");
  assert_eq!(accounts.linked.lock().as_slice(), [("bob".to_owned(), "acct-7".to_owned())]);

  let later = self::opened();
  block_on(auth.begin(&later, sign_in("google"))).unwrap();
  block_on(auth.advance(&later, creds("bob", "builder"))).unwrap();
  assert_eq!(later.cell.identity().unwrap().subject, "acct-7", "the linked subject signs in as the account");
}

#[test]
fn an_enrol_the_resolver_refuses_leaves_the_session_as_it_was() {
  let accounts = Arc::new(Accounts::default());
  let auth = auth(&accounts);
  let opened = opened();
  opened.cell.set_identity(Some(who("acct-7")));
  block_on(auth.begin(&opened, Start::enrol("/settings", who("acct-7")))).unwrap();
  let refused = block_on(auth.advance(&opened, creds("mallory", "evil"))).unwrap_err();
  assert!(matches!(refused, AuthError::Denied(_)), "{refused:?}");
  assert_eq!(opened.cell.identity().unwrap().subject, "acct-7");
}

#[test]
fn without_a_resolver_an_enrol_of_another_subject_is_still_refused() {
  let auth = Auth::new(Arc::new(Issuer));
  let opened = opened();
  opened.cell.set_identity(Some(who("acct-7")));
  block_on(auth.begin(&opened, Start::enrol("/settings", who("acct-7")))).unwrap();
  assert!(matches!(block_on(auth.advance(&opened, creds("bob", "builder"))), Err(AuthError::Denied(_))));
}

#[test]
fn the_resolver_is_told_the_method_a_choice_picked() {
  let accounts = Arc::new(Accounts::default());
  let methods = snapfire_fsr_auth::Methods::new().method("password", Arc::new(Issuer)).method("google", Arc::new(Issuer));
  let auth = Auth::new(Arc::new(methods)).with_resolver(accounts.clone());
  let opened = opened();
  assert!(matches!(block_on(auth.begin(&opened, Start::sign_in("/home"))).unwrap(), Step::Present { kind, .. } if kind == "choose"));
  let mut answer = creds("alice", "wonder");
  answer.insert("method".to_owned(), Value::str("google"));
  block_on(auth.advance(&opened, answer)).unwrap();
  assert_eq!(accounts.asked.lock()[0].0.as_deref(), Some("google"));
}
