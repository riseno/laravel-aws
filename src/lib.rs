//! Any AWS SDK for Rust client in Laravel Rust, configured from the application's environment.
//!
//! [`AwsServiceProvider`] registers [`Aws`], which loads one `SdkConfig` from [`AwsConfig`]:
//! the region, endpoint and access key that Laravel's own SQS and SES drivers read, and the AWS
//! SDK's default credential chain when no key is set. [`Aws::client`] and [`client`] build a
//! client of any `aws-sdk-*` crate from it, once per type. Every request goes through Laravel's
//! HTTP client, so each operation's span holds an `http_client` span for each attempt, and
//! `laravel::http::client::fake()` answers the requests in tests. [`AwsHttpClient::Sdk`] and
//! [`sdk_http_client`] send them with the AWS SDK's own HTTP client instead. `aws:whoami` prints
//! the account and ARN the credentials belong to.

mod aws;
mod command;
mod config;
mod http;
mod provider;

pub use aws::{Aws, client};
pub use config::{AwsConfig, AwsHttpClient};
pub use http::sdk_http_client;
pub use provider::AwsServiceProvider;
