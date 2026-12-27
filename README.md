# laravel-aws

[AWS SDK for Rust](https://github.com/awslabs/aws-sdk-rust) clients in [Laravel Rust](https://laravel.com/rust), configured from the application's environment.

## Why

- Laravel Rust's S3 disk, SQS queue and SES mailer each build an AWS client the application can't reach. This crate gives each service a client built from one shared config, read from the same variables.
- Requests go through Laravel's HTTP client, so they show up in Laravel's tracing, and `client::fake()` answers them in tests.
- It's the counterpart of [aws/aws-sdk-php-laravel](https://github.com/aws/aws-sdk-php-laravel) for PHP, and of [laravel-azure](https://github.com/riseno/laravel-azure) and [laravel-gcp](https://github.com/riseno/laravel-gcp).

## Requirements

- Rust 1.99 or newer.
- `laravel-rust` 0.7.0. For `laravel-rust` 0.5, use laravel-aws 0.4; for 0.4, use 0.3; for 0.3, use 0.2; for 0.2, use 0.1.

## Install

Turn on a feature for each [service](#services) you call. STS needs none:

```toml
laravel-aws = { version = "0.5", features = ["s3", "dynamodb"] }
```

Then register the provider in `src/app.rs`:

```rust
.with_providers(|providers| {
    providers.add(laravel_aws::AwsServiceProvider);
})
```

## At a glance

```rust
// Get a service's client from anywhere in the application, one Cargo feature each
let s3 = laravel_aws::s3().await?;             // "s3": aws_sdk_s3::Client
let dynamodb = laravel_aws::dynamodb().await?; // "dynamodb": aws_sdk_dynamodb::Client
let sts = laravel_aws::sts().await?;           // always there

// Or ask the injected service, in a handler, command or job
async fn publish(aws: Inject<Aws>) -> laravel::Result<()> { aws.sns().publish().topic_arn(ORDERS).message("shipped").send().await?; Ok(()) }

// Call the SDK's own API. Its crate is re-exported under the service's name
s3.put_object().bucket("invoices").key("2026/42.pdf").body(pdf.into()).send().await?;
use laravel_aws::dynamodb::types::AttributeValue;

// Any other aws-sdk-* client, built once from the shared config
let textract = laravel_aws::client(aws_sdk_textract::Client::new).await?;

// A role in a customer's account, with its own cached credentials and the same clients
let customer = laravel_aws::assume_role(&tenant.role_arn).external_id(&tenant.external_id).await?;

// One service with settings of its own, from its config builder
let ses = aws.client(|config| sesv2::Client::from_conf(sesv2::config::Builder::from(config).region(Region::new("us-east-1")).build()));

// The SDK's own HTTP client, for every client with AWS_HTTP_CLIENT=sdk, or for one
let s3 = aws.client(|config| s3::Client::from_conf(s3::config::Builder::from(config).http_client(laravel_aws::sdk_http_client()).build()));

// Check whose credentials the application signs with: `cargo run -- aws:whoami`

// In tests, Laravel's HTTP fake answers the AWS requests
let _http = client::fake().with("dynamodb.eu-west-1.amazonaws.com/*", tables).prevent_stray_requests();
```

## Contents

- [Configuration](#configuration)
- [Credentials](#credentials)
- [Getting a client](#getting-a-client)
- [Services](#services)
- [A client of your own](#a-client-of-your-own)
- [A role in another account](#a-role-in-another-account)
- [LocalStack](#localstack)
- [Choosing the HTTP client](#choosing-the-http-client)
- [Tracing](#tracing)
- [Testing](#testing)
- [Limits](#limits)

The [API reference](docs/api.md) lists every public item, variable, feature and error.

## Configuration

Point the clients at your account in `.env`, with the variables Laravel's SQS and SES drivers read:

```ini
AWS_ACCESS_KEY_ID=your-access-key-id
AWS_SECRET_ACCESS_KEY=your-secret-access-key
AWS_DEFAULT_REGION=eu-west-1
```

Without the key, the [default chain](#credentials) finds the credentials, and without a region, the AWS SDK reads the profile's or the instance's. [docs/api.md](docs/api.md#configuration) lists every variable, with its default and its `AwsConfig` field. `AwsConfig` is an ordinary [configuration section](https://laravel.com/rust/docs/configuration), so `with_config` can change any of it:

```rust
.with_config(|config, _env| {
    config.section_mut::<laravel_aws::AwsConfig>().region = Some("eu-west-1".into());
})
```

The config is loaded the first time a client is asked for, so an application that never calls AWS never looks for credentials. The AWS SDK reads every other variable itself, such as `AWS_PROFILE`, `AWS_MAX_ATTEMPTS` and `AWS_ENDPOINT_URL_<SERVICE>`, from the process's environment, which `Application::run` loads `.env` into.

## Credentials

Without `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, the clients sign with what the AWS SDK's default chain finds, in this order:

1. The `AWS_*` variables of the process.
2. The profile in `~/.aws/config` and `~/.aws/credentials`, SSO, `credential_process` and assumed roles included.
3. Web identity, as on EKS.
4. The ECS task role.
5. The EC2 instance role.

The credentials are cached and refreshed for every client together. To check which ones the application ends up with, run:

```sh
cargo run -- aws:whoami
```

```text
Account: 123456789012
ARN: arn:aws:iam::123456789012:user/alice
```

It calls STS `GetCallerIdentity`, which needs no permission.

## Getting a client

Ask `laravel_aws` for a service's client, from anywhere in the application:

```rust
let s3 = laravel_aws::s3().await?;
s3.put_object().bucket("invoices").key("2026/42.pdf").body(pdf.into()).send().await?;
```

Or take the `Aws` service as an argument of a handler, a command or a job:

```rust
use laravel::container::Inject;
use laravel_aws::Aws;

async fn publish(aws: Inject<Aws>) -> laravel::Result<()> {
    aws.sns().publish().topic_arn("arn:aws:sns:eu-west-1:123456789012:orders").message("shipped").send().await?;

    Ok(())
}
```

Each client is built once, the first time it's asked for, and later calls return a clone of it. Every clone shares the connections and the cached credentials.

Each service's SDK crate is re-exported under the service's name, so its types need no dependency of your own:

```rust
use laravel_aws::dynamodb::types::AttributeValue;
use laravel_aws::s3::primitives::ByteStream;
```

## Services

Each feature packages one AWS service and compiles its SDK crate, so turn on only the ones you call:

| Feature | Service | Client |
| --- | --- | --- |
| `bedrockruntime` | Amazon Bedrock Runtime | `laravel_aws::bedrockruntime()` |
| `cloudfront` | Amazon CloudFront | `laravel_aws::cloudfront()` |
| `cloudwatch` | Amazon CloudWatch | `laravel_aws::cloudwatch()` |
| `cloudwatchlogs` | Amazon CloudWatch Logs | `laravel_aws::cloudwatchlogs()` |
| `dynamodb` | Amazon DynamoDB | `laravel_aws::dynamodb()` |
| `eventbridge` | Amazon EventBridge | `laravel_aws::eventbridge()` |
| `kms` | AWS KMS | `laravel_aws::kms()` |
| `lambda` | AWS Lambda | `laravel_aws::lambda()` |
| `s3` | Amazon S3 | `laravel_aws::s3()` |
| `secretsmanager` | AWS Secrets Manager | `laravel_aws::secretsmanager()` |
| `sesv2` | Amazon SES | `laravel_aws::sesv2()` |
| `sns` | Amazon SNS | `laravel_aws::sns()` |
| `sqs` | Amazon SQS | `laravel_aws::sqs()` |
| `ssm` | AWS Systems Manager | `laravel_aws::ssm()` |
| *none* | AWS STS | `laravel_aws::sts()` |

Every service has the same three parts, which one macro generates: `aws.<service>()`, `laravel_aws::<service>().await`, and the SDK crate under the service's name, such as `laravel_aws::lambda::types`. [docs.rs](https://docs.rs/laravel-aws) shows six of them, S3, SQS, SES, DynamoDB, SNS and Secrets Manager, with STS: checking all 14 SDK crates at once runs out of its memory. [docs/api.md](docs/api.md#features) has each feature's crate and what it compiles.

## A client of your own

Build a client of a service this crate doesn't package, or with settings of your own, from the shared config. For another service, add its SDK crate without its default features:

```toml
aws-sdk-textract = { version = "1", default-features = false }
```

Then pass its `Client::new` to `laravel_aws::client`, or to `aws.client`:

```rust
let textract = laravel_aws::client(aws_sdk_textract::Client::new).await?;
```

For one service's own region, endpoint or credentials, where the PHP package takes them in `config/aws.php`, build its client from the service's config builder, which starts from the shared config:

```rust
use laravel_aws::sesv2::config::{Builder, Region};

let ses = aws.client(|config| {
    laravel_aws::sesv2::Client::from_conf(Builder::from(config).region(Region::new("us-east-1")).build())
});
```

`client` keeps one client of each type, whichever is built first, in the same place as the packaged methods, so `aws.sesv2()` would return this client, or this would return `aws.sesv2()`'s. Build it this way in one function that the application calls instead. A service's endpoint can also come from `AWS_ENDPOINT_URL_<SERVICE>`, with no code. For a second client of the same service, such as S3 in two regions, build it from `aws.config()` and keep it yourself.

## A role in another account

To act in a customer's AWS account, assume a role there whose trust policy lets the application in. Pass its ARN and the external ID the policy asks for, and await it for that account's `Aws`, with the same clients:

```rust
use std::time::Duration;

let customer = laravel_aws::assume_role("arn:aws:iam::444455556666:role/reqit")
    .external_id(&tenant.external_id)
    .session_name("reqit")              // what the customer's CloudTrail shows
    .duration(Duration::from_secs(900)) // an hour without it
    .region("us-east-1")                // the application's without it
    .await?;

let identity = customer.sts().get_caller_identity().send().await?; // Account: 444455556666
let sso = customer.client(aws_sdk_ssoadmin::Client::new);
```

Or start from the injected service, with `aws.assume_role(arn)`.

- The application's own [credentials](#credentials) assume the role, with STS `AssumeRole`, the first time one of its clients calls AWS. The role's credentials are refreshed before they expire.
- The same ARN, external ID, session name, duration and region return the same `Aws`, from any request or job, so its credentials are shared. Two external IDs never share them.
- When AWS refuses, the client's error says what to fix: the role's trust policy and its external ID, or the application's own credentials. Print it with `DisplayErrorContext`.
- In tests, `client::fake()` answers `AssumeRole` as it answers any call. `tests/assume_role.rs` has STS's answer to copy.

## LocalStack

Point every client at [LocalStack](https://www.localstack.cloud) with `AWS_ENDPOINT_URL`, in `.env`:

```ini
AWS_ENDPOINT_URL=http://localhost:4566
AWS_ACCESS_KEY_ID=test
AWS_SECRET_ACCESS_KEY=test
AWS_DEFAULT_REGION=us-east-1
```

S3 on `localhost` usually needs path-style URLs, which only S3's own config builder sets:

```rust
let s3 = aws.client(|config| {
    laravel_aws::s3::Client::from_conf(laravel_aws::s3::config::Builder::from(config).force_path_style(true).build())
});
```

- Laravel's own S3 disk, SQS queue and SES mailer read `AWS_ENDPOINT_URL` too, so they go to LocalStack as well, unless a driver's own endpoint is set: `AWS_ENDPOINT` for the S3 disk, `AWS_ENDPOINT_URL_SQS` and `AWS_ENDPOINT_URL_SESV2`.
- This crate's S3 client reads neither `AWS_ENDPOINT` nor `AWS_USE_PATH_STYLE_ENDPOINT`. They're the S3 disk's, as in Laravel for PHP, and an endpoint such as Cloudflare R2's or MinIO's is no place to send DynamoDB or SQS. Point the client elsewhere with `AWS_ENDPOINT_URL_S3`.

## Choosing the HTTP client

Send the requests with the AWS SDK's own HTTP client, hyper with rustls, for large S3 transfers. Set `AWS_HTTP_CLIENT=sdk` for every client, or `http_client` in `with_config`:

```rust
.with_config(|config, _env| {
    config.section_mut::<laravel_aws::AwsConfig>().http_client = laravel_aws::AwsHttpClient::Sdk;
})
```

Or give `sdk_http_client()` to one service's config builder, and keep Laravel's for the rest:

```rust
let s3 = aws.client(|config| {
    laravel_aws::s3::Client::from_conf(
        laravel_aws::s3::config::Builder::from(config)
            .http_client(laravel_aws::sdk_http_client())
            .build(),
    )
});
```

Its requests go out as the SDK built them, byte for byte, which lifts the four [limits](#limits) of Laravel's client. For calls in a task started with `tokio::spawn`, use `AWS_HTTP_CLIENT=sdk`: a client built with `sdk_http_client()` still looks up credentials, such as an instance role's, with the shared config's client. Downloads stream with either client.

What you give up: `client::fake()` doesn't answer these requests, and they have no `http_client` span, though the SDK's span for each operation stays. To fake them in tests anyway, set `("AWS_HTTP_CLIENT", "laravel")` in `with_envs` in `src/testing.rs`. A client built with `sdk_http_client()` always sends with it, so test that one against LocalStack.

## Tracing

The AWS SDK opens a `debug` span for each operation, such as `DynamoDB.ListTables`, and each attempt's request is an `http_client` span inside it, from Laravel's HTTP client:

```text
DynamoDB.ListTables > try_op > try_attempt > http_client
```

Laravel's OpenTelemetry exporter exports every `debug` span, so both reach your tracing tool, under the request, job or command that made the call. [docs/api.md](docs/api.md#tracing) has each span's attributes and the `traceparent` header.

The SDK opens about ten more `debug` spans inside each operation, such as `try_op`, `serialization` and `orchestrate_endpoint`. This filter leaves them out, and keeps each operation's span and its `http_client` spans:

```rust
use tracing_subscriber::filter::filter_fn;

let aws_operations_only = filter_fn(|metadata| {
    !metadata.is_span()
        || !metadata.target().starts_with("aws_")
        || metadata.target().starts_with("aws_sdk_")
});
```

It has to wrap the layers it filters, as in a subscriber your application installs itself. A call's spans are then `DynamoDB.ListTables > http_client`, as `tests/span_filter.rs` checks:

```rust
tracing_subscriber::registry().with(aws_operations_only).with(layers)
```

Laravel's own logger can't take the filter yet, as [Limits](#limits) says.

## Testing

Fake the service's answer with `laravel::http::client::fake()`, by URL, so tests make no calls to AWS:

```rust
use laravel::http::client;
use laravel::testing::prelude::*;

#[laravel::test]
async fn lists_the_tables(_app: Application) {
    let http = client::fake()
        .with(
            "dynamodb.eu-west-1.amazonaws.com/*",
            client::response()
                .header("content-type", "application/x-amz-json-1.0")
                .body(r#"{"TableNames":["users"]}"#),
        )
        .prevent_stray_requests();

    let dynamodb = laravel_aws::dynamodb().await.unwrap();
    let tables = dynamodb.list_tables().send().await.unwrap();

    assert_eq!(tables.table_names(), ["users"]);
    http.assert_sent(|request| request.header("x-amz-target") == Some("DynamoDB_20120810.ListTables"));
}
```

Set a test key and a region in `with_envs` in `src/testing.rs`, so the tests never reach your own credentials:

```rust
("AWS_ACCESS_KEY_ID", "test"),
("AWS_SECRET_ACCESS_KEY", "test"),
("AWS_DEFAULT_REGION", "eu-west-1"),
```

The recorded request has the SDK's headers, so a test can check its signature, `x-amz-target` or body. Without `prevent_stray_requests`, a request no pattern matches gets an empty `200`, so keep it on to catch a call you didn't fake.

This crate's own tests reach no AWS service: the unit tests sit next to their code, and each file in `tests/` says what it checks in its first line. All but `tests/whoami.rs` need the `dynamodb` feature, so run them with `cargo test --all-features`.

## Limits

With Laravel's HTTP client, the default. [The SDK's own](#choosing-the-http-client) lifts all four:

- AWS calls work only inside the application: while it handles a request or runs a command, job or scheduled task, and in `Application::scope`. A call in a task started with `tokio::spawn` fails and says so; start it with `laravel::task::spawn` instead.
- A streaming request body, such as an S3 upload from a file, is read into memory first. Upload large objects in parts. Response bodies stream.
- Laravel's client parses each URL, which resolves `.` and `..` path segments, so an S3 key with such a segment fails its signature.
- A header the SDK sets twice keeps only its last value.

With either client:

- Each [role](#a-role-in-another-account) the application assumes stays in memory until it stops.
- Variables given only to the application's builder, with `with_env`, reach the variables [docs/api.md](docs/api.md#configuration) lists, but not the ones the AWS SDK reads itself.
- Laravel Rust 0.3.0's logger can't take the [span filter](#tracing): `with_logging` adds a layer next to the exporter rather than around it, and the exporter takes every `debug` span. Until Laravel can wrap its layers in a filter, the SDK's inner spans stay in its export.

## License

MIT. See [LICENSE](LICENSE).
