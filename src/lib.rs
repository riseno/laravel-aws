//! AWS SDK for Rust clients in Laravel Rust, configured from the application's environment.
//!
//! [`AwsServiceProvider`] registers [`Aws`], which loads one `SdkConfig` from [`AwsConfig`]:
//! the region, endpoint and access key that Laravel's own SQS and SES drivers read, and the AWS
//! SDK's default credential chain when no key is set. Each service this crate packages, behind
//! the Cargo feature of its name, has a helper, such as `laravel_aws::s3().await?`, a method of
//! [`Aws`], such as `aws.s3()`, and its `aws-sdk-*` crate under its name, such as
//! `laravel_aws::s3::types`. [`client`] and [`Aws::client`] build a client of any other
//! `aws-sdk-*` crate. Each client is built once. [`Aws::assume_role`] and [`assume_role`] give
//! the [`Aws`] of a role in another account, with credentials of its own.
//!
//! Every request goes through Laravel's HTTP client, so each operation's span holds an
//! `http_client` span for each attempt, and `laravel::http::client::fake()` answers the requests
//! in tests. [`AwsHttpClient::Sdk`] and [`sdk_http_client`] send them with the AWS SDK's own HTTP
//! client instead. `aws:whoami` prints the account and ARN the credentials belong to.

mod aws;
mod command;
mod config;
mod http;
mod provider;
mod role;
mod services;

pub use aws::{Aws, client};
pub use config::{AwsConfig, AwsHttpClient};
pub use http::sdk_http_client;
pub use provider::AwsServiceProvider;
pub use role::{PendingRole, assume_role};
pub use services::*;
