//! An application with the provider, a test access key and a region.

#![allow(dead_code, reason = "each test file uses some of these")]

use std::sync::{Arc, Mutex};

use laravel::foundation::ApplicationBuilder;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::testing::prelude::*;
use laravel_aws::AwsServiceProvider;
use tracing::Subscriber;
use tracing::span::{Attributes, Id};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE")
        .with_env("AWS_SECRET_ACCESS_KEY", "test-secret")
        .with_env("AWS_DEFAULT_REGION", "eu-west-1")
        .with_env("AWS_ENDPOINT_URL", "null")
        .with_providers(|providers| {
            providers.add(AwsServiceProvider);
        })
}

pub fn app() -> Application {
    configure().create()
}

/// DynamoDB's answer to `ListTables`.
pub fn tables() -> FakeResponse {
    client::response()
        .header("content-type", "application/x-amz-json-1.0")
        .body(r#"{"TableNames":["users"]}"#)
}

/// STS's answer to `GetCallerIdentity`.
pub fn caller() -> FakeResponse {
    client::response().header("content-type", "text/xml").body(
        r#"<GetCallerIdentityResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <GetCallerIdentityResult>
    <Arn>arn:aws:iam::123456789012:user/alice</Arn>
    <UserId>AIDAEXAMPLE</UserId>
    <Account>123456789012</Account>
  </GetCallerIdentityResult>
  <ResponseMetadata><RequestId>4f2a9c1e-0000-4000-8000-000000000000</RequestId></ResponseMetadata>
</GetCallerIdentityResponse>"#,
    )
}

/// Each span that opens, as the path of span names to it, such as `invoke > http_client`.
#[derive(Clone, Default)]
pub struct Spans(Arc<Mutex<Vec<String>>>);

impl Spans {
    pub fn paths(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, _attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let span = context.span(id).expect("the span just opened");
        let path: Vec<_> = span.scope().from_root().map(|span| span.name()).collect();

        self.0.lock().unwrap().push(path.join(" > "));
    }
}

/// Whether the request carries a SigV4 signature of the test key for `region` and `service`.
pub fn signed_for(request: &Request, region: &str, service: &str) -> bool {
    request
        .header("authorization")
        .is_some_and(|authorization| {
            authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/")
                && authorization.contains(&format!("/{region}/{service}/aws4_request"))
        })
}
