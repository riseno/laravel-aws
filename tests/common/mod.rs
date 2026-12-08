//! An application with the provider, a test access key and a region.

#![allow(dead_code, reason = "each test file uses some of these")]

use laravel::foundation::ApplicationBuilder;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::testing::prelude::*;
use laravel_aws::AwsServiceProvider;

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

/// Whether the request carries a SigV4 signature of the test key for `region` and `service`.
pub fn signed_for(request: &Request, region: &str, service: &str) -> bool {
    request
        .header("authorization")
        .is_some_and(|authorization| {
            authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/")
                && authorization.contains(&format!("/{region}/{service}/aws4_request"))
        })
}
