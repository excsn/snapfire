export type FailureKind =
  | "invalid"
  | "unauthorized"
  | "payment_required"
  | "forbidden"
  | "not_found"
  | "method_not_allowed"
  | "not_acceptable"
  | "proxy_authentication_required"
  | "request_timeout"
  | "conflict"
  | "gone"
  | "length_required"
  | "precondition_failed"
  | "content_too_large"
  | "uri_too_long"
  | "unsupported_media_type"
  | "range_not_satisfiable"
  | "expectation_failed"
  | "misdirected_request"
  | "unprocessable_content"
  | "locked"
  | "failed_dependency"
  | "too_early"
  | "upgrade_required"
  | "precondition_required"
  | "too_many_requests"
  | "request_header_fields_too_large"
  | "unavailable_for_legal_reasons"
  | "internal"
  | "not_implemented"
  | "bad_gateway"
  | "unavailable"
  | "timeout"
  | "http_version_not_supported"
  | "variant_also_negotiates"
  | "insufficient_storage"
  | "loop_detected"
  | "not_extended"
  | "network_authentication_required";

export interface Identity {
  subject: string;
  claims: Record<string, unknown>;
}

/** What a loader or action body sees. Generated types narrow `params`, `session` and `services` per application. */
export interface Ctx<Params = Record<string, string>, Session = Record<string, any>, Services = Record<string, Record<string, (args?: Record<string, unknown>) => Promise<any>>>> {
  params: Params;
  query: Record<string, string>;
  session: Session;
  identity: Identity | null;
  /** The request's locale as the configuration spells it, `fr_FR` or `fr`; `en` without a `[locales]` section. */
  locale: string;
  services: Services;
  now: bigint;
}

export interface ActionCtx<Input, Params = Record<string, string>, Session = Record<string, any>, Services = Ctx["services"]> extends Ctx<Params, Session, Services> {
  input: Input;
}

/** What a `catch` binds for a failure nothing threw: a `fail`, a call that failed or the interpreter. `catch (e) { const why = (e as Failure).kind; }` */
export interface Failure {
  name: string;
  kind: FailureKind;
  message: string;
}

/** Fails the body with a kind the runtime maps onto a status. A statement, never an expression. */
export function fail(kind: FailureKind, message: string): never;

/** Leaves `message` for the next render of this visitor, which a page reads once as its `action_notice` prop: "The rule was added" after a form post that redirects. A statement in an action, never an expression. */
export function notice(message: string): void;

/** Ends an action or a route handler and sends its caller to `to`, a path on this origin. A form post or a route handler is answered with a 303 there; a call from `actions` navigates there. The `Response` it makes may also be returned or held: `return redirect(to)`. A loader or middleware holds none. */
export function redirect(to: string): never;

/** Runs `work` once the response is written, whether the body returned or failed: logging, analytics, a cache to warm. `work` sees what the names it reads held when `after` was called and cannot write the session, whose cookie is already sent. A failure in it is logged and changes nothing the caller saw. */
export function after(work: () => unknown): void;
/** Marks `value` as server only for the rest of the request and answers it unchanged. A string needs at least 8 characters; for an object or an array every string of 8 or more characters it holds is marked. A response to the browser that would carry a marked string, whole or inside a longer one, is refused with a 500 naming `why`. */
export function taint<T>(value: T, why: string): T;

/** How long a `cached` function's answer is kept and who may share it, spelled as a contract method's cache: durations such as `"30s"`, `"5m"` or `"1h"`. A write to one of `tags` drops the answer. `scope` is `"shared"` for one answer every caller reads, `"subject"` for one per signed-in subject; with neither, an anonymous call reads the one answer and a signed-in call runs. `stale` serves the last answer for that long past `ttl` while it is worked out again behind it. It needs `scope: "shared"`. */
export interface CachePolicy {
  ttl: string;
  tags?: string[];
  scope?: "shared" | "subject";
  stale?: string;
}

/** `fn` with its answers kept by its arguments, the request values it reads and the generations of `policy.tags`, under `[cache]`; without `[cache]` it runs on every call. Written where a module-level `const` declares it, with `policy` an object literal. The build refuses a function that reads the clock, randomness, the session, the store, a native module or a method that writes. A change to the function starts it from nothing. So does a rebuild. A page's or a layout's default export wrapped in `cached` has its render kept under `policy` instead. */
export function cached<F extends (...args: any[]) => unknown>(fn: F, policy: CachePolicy): F;

/** Declares an action. The type argument names the input type the build emits into the contract. */
export function action<Input = void, Out = unknown>(body: (ctx: ActionCtx<Input>) => Promise<Out>): (ctx: ActionCtx<Input>) => Promise<Out>;
