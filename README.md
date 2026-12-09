# laravel-aws

[AWS SDK for Rust](https://github.com/awslabs/aws-sdk-rust) clients in [Laravel Rust](https://laravel.com/rust), the counterpart of [aws/aws-sdk-php-laravel](https://github.com/aws/aws-sdk-php-laravel) for PHP. Laravel Rust's S3 disk, SQS queue and SES mailer each build an AWS client of their own, which an application can't reach. This crate packages the AWS services an application calls most, and gives each one a client built from one shared config, read from the same variables as those drivers: `laravel_aws::s3().await?`. By default every AWS request goes through Laravel's HTTP client, so it shows up in Laravel's tracing and `client::fake()` answers it in tests. For large S3 transfers, a client or the whole application can use [the AWS SDK's own HTTP client](#the-sdks-http-client) instead.

Requires Rust 1.99 or newer and `laravel-rust` 0.3.0. Add it with a feature for each [service](#services) you call:

```toml
laravel-aws = { version = "0.2", features = ["s3", "dynamodb"] }
```

For `laravel-rust` 0.2, use `version = "0.1"`. Then register the provider in `src/app.rs`:

```rust
.with_providers(|providers| {
    providers.add(laravel_aws::AwsServiceProvider);
})
```

## Configuration

| Variable | Default | What it sets |
| --- | --- | --- |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | *none* | The access key every client signs with, when both are set. Otherwise the AWS SDK's [default credential chain](#credentials) finds one |
| `AWS_SESSION_TOKEN` | *none* | The session token of temporary credentials |
| `AWS_DEFAULT_REGION`, or `AWS_REGION` | *none* | The region. Without one, the AWS SDK reads the profile's, or the instance's |
| `AWS_ENDPOINT_URL` | *none* | The endpoint of every service, such as [LocalStack](#localstack)'s |
| `AWS_ENDPOINT_URL_<SERVICE>`, such as `AWS_ENDPOINT_URL_DYNAMODB` | *none* | One service's endpoint, which wins over `AWS_ENDPOINT_URL`. The AWS SDK reads it from the process's environment or the profile |
| `AWS_HTTP_CLIENT` | `laravel` | The HTTP client that sends the requests: `laravel` for Laravel's, or `sdk` for [the AWS SDK's own](#the-sdks-http-client) |

`AwsConfig` is an ordinary [configuration section](https://laravel.com/rust/docs/configuration), so `with_config` can change any of it:

```rust
.with_config(|config, _env| {
    config.section_mut::<laravel_aws::AwsConfig>().region = Some("eu-west-1".into());
})
```

The config is loaded the first time a client is asked for, so an application that never calls AWS never looks for credentials. Everything this table doesn't name, such as `AWS_PROFILE`, `AWS_CONFIG_FILE`, `AWS_MAX_ATTEMPTS` and the profile's settings, the AWS SDK reads itself, from the process's environment. `Application::run` loads `.env` into it first, so those variables can go in `.env` too.

### Credentials

Without `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, the clients sign with what the AWS SDK's default chain finds, in this order: the `AWS_*` variables of the process, the profile in `~/.aws/config` and `~/.aws/credentials` (SSO, `credential_process` and assumed roles included), web identity, as on EKS, the ECS task role, and the EC2 instance role. The credentials are cached and refreshed for every client together.

To check which credentials the application ends up with, run:

```sh
cargo run -- aws:whoami
```

```text
Account: 123456789012
ARN: arn:aws:iam::123456789012:user/alice
```

It calls STS `GetCallerIdentity`, which needs no permission. The command costs no extra dependency, since the AWS SDK's config loader already depends on STS, for assumed roles and web identity.

## Getting clients

Ask `laravel_aws` for the service's client, from anywhere in the application:

```rust
let s3 = laravel_aws::s3().await?;
s3.put_object().bucket("invoices").key("2026/42.pdf").body(pdf.into()).send().await?;
```

Or take the `Aws` service as an argument of a handler, a command or a job, and ask it:

```rust
use laravel::container::Inject;
use laravel_aws::Aws;

async fn publish(aws: Inject<Aws>) -> laravel::Result<()> {
    aws.sns().publish().topic_arn("arn:aws:sns:eu-west-1:123456789012:orders").message("shipped").send().await?;

    Ok(())
}
```

Each client is built once, the first time it's asked for, and later calls return a clone of it. AWS SDK clients are cheap to clone, and every clone shares the connections and the cached credentials.

The service's SDK crate comes along under the same name, so its types need no dependency of your own:

```rust
use laravel_aws::dynamodb::types::AttributeValue;
use laravel_aws::s3::primitives::ByteStream;
```

### Services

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

Each feature compiles one SDK crate, so turn on only the services you call. The crates come without their own HTTP client, which this crate replaces, and with `rt-tokio`, for `ByteStream::from_path`. S3 also has `sigv4a`, for Multi-Region Access Points.

[docs.rs](https://docs.rs/laravel-aws) shows six of them, S3, SQS, SES, DynamoDB, SNS and Secrets Manager, with STS: checking all 14 SDK crates at once runs out of its memory. All 14 in the table have the same API, which one macro generates: `aws.<service>()`, `laravel_aws::<service>().await`, and the SDK crate under the service's name, such as `laravel_aws::lambda::types`.

For a service this crate doesn't package, add its SDK crate, without its default features, and pass its `Client::new` to `laravel_aws::client` or `aws.client`:

```toml
aws-sdk-textract = { version = "1", default-features = false }
```

```rust
let textract = laravel_aws::client(aws_sdk_textract::Client::new).await?;
```

### One service's settings

The PHP package takes per-service settings in `config/aws.php`. Here, build that service's client from its own config builder, which starts from the shared config:

```rust
use laravel_aws::sesv2::config::{Builder, Region};

let ses = aws.client(|config| {
    laravel_aws::sesv2::Client::from_conf(Builder::from(config).region(Region::new("us-east-1")).build())
});
```

`aws.sesv2()` returns whichever SES client was built first, so build it this way in one function that the application calls instead. A service's endpoint can also come from `AWS_ENDPOINT_URL_<SERVICE>`, with no code. For a second client of the same service, such as S3 in two regions, build it from `aws.config()` and keep it yourself.

## LocalStack

Point every client at LocalStack with one variable in `.env`:

```ini
AWS_ENDPOINT_URL=http://localhost:4566
AWS_ACCESS_KEY_ID=test
AWS_SECRET_ACCESS_KEY=test
AWS_DEFAULT_REGION=us-east-1
```

Laravel's own S3 disk, SQS queue and SES mailer load their config with the AWS SDK's loader too, which reads `AWS_ENDPOINT_URL` from the process's environment, and `Application::run` loads `.env` into it. So they go to LocalStack as well, unless a driver's own endpoint is set: `AWS_ENDPOINT` for the S3 disk, `AWS_ENDPOINT_URL_SQS` and `AWS_ENDPOINT_URL_SESV2`.

An S3 client from this crate reads neither `AWS_ENDPOINT` nor `AWS_USE_PATH_STYLE_ENDPOINT`. Those variables are the S3 disk's, as they are in Laravel for PHP, and an S3 endpoint such as Cloudflare R2's or MinIO's is no place to send DynamoDB or SQS. Point the client at another endpoint with `AWS_ENDPOINT_URL_S3`. S3 on `localhost` usually needs path-style URLs, which only S3's own builder sets:

```rust
let s3 = aws.client(|config| {
    laravel_aws::s3::Client::from_conf(laravel_aws::s3::config::Builder::from(config).force_path_style(true).build())
});
```

## The SDK's HTTP client

The requests go through Laravel's HTTP client unless you ask for the AWS SDK's own: hyper with rustls, as Laravel's S3 disk, SQS queue and SES mailer use. Set `AWS_HTTP_CLIENT=sdk` for every client, or `http_client` in `with_config`:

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

Pick it for large S3 transfers. Its requests send what the SDK built, byte for byte, which lifts the [limits](#limits) of Laravel's client:

- An upload streams its body, so an object read from a file isn't held in memory first.
- The URL goes out as the SDK signed it, so an object key with a `.` or `..` segment works.
- A header the SDK sets twice keeps both values.
- With `AWS_HTTP_CLIENT=sdk`, a call also works in a task started with `tokio::spawn`. A client built with `sdk_http_client()` still looks up credentials, such as an instance role's, with the shared config's client.

Downloads stream with either client. What you give up: `client::fake()` doesn't answer these requests, and they have no `http_client` span, though the SDK's span for each operation stays. To fake them in tests anyway, set `("AWS_HTTP_CLIENT", "laravel")` in `with_envs` in `src/testing.rs`. A client built with `sdk_http_client()` always sends with it, so test that one against LocalStack.

## Tracing

The AWS SDK opens a `debug` span for each operation, named after the service and the operation, such as `DynamoDB.ListTables`, with the `rpc.service`, `rpc.method` and `rpc.system` attributes. This crate sends the SDK's requests with Laravel's HTTP client, so each attempt is an `http_client` span inside it, with the method, the URL and the status:

```text
DynamoDB.ListTables > try_op > try_attempt > http_client
```

Laravel's OpenTelemetry exporter exports every `debug` span, so both reach your tracing tool, under the request, job or command that made the call. With Laravel's `opentelemetry` feature, the `http_client` span adds its `traceparent` header after the SDK has signed the request, so the signature doesn't cover it. A client on [the SDK's own HTTP client](#the-sdks-http-client) has no `http_client` span.

### The SDK's inner spans

The SDK opens about ten more `debug` spans inside each operation, such as `try_op`, `serialization` and `orchestrate_endpoint`, and they're exported too. This filter keeps each operation's span and its `http_client` spans, and leaves out the other spans of the AWS crates:

```rust
use tracing_subscriber::filter::filter_fn;

let aws_operations_only = filter_fn(|metadata| {
    !metadata.is_span()
        || !metadata.target().starts_with("aws_")
        || metadata.target().starts_with("aws_sdk_")
});
```

It has to wrap the layers it filters, as in a subscriber your application installs itself:

```rust
tracing_subscriber::registry().with(aws_operations_only).with(layers)
```

A call's spans are then `DynamoDB.ListTables > http_client`, as `tests/span_filter.rs` checks. Laravel Rust 0.3.0's own logger can't take the filter yet: `with_logging` adds a layer next to the exporter rather than around it, and the exporter takes every `debug` span whatever a layer next to it says. Until Laravel can wrap its layers in a filter, the inner spans stay in its export.

## Testing

`laravel::http::client::fake()` answers the AWS requests, so tests make no calls to AWS. Fake the service's answer by URL, as the service would send it:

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

This crate's unit tests sit next to the code they test: the variables, the credentials and the default chain, `AWS_HTTP_CLIENT`, the client cache, and a client of every packaged service. `tests/whoami.rs` runs `aws:whoami` and its failure against the fake. The other tests need the `dynamodb` feature, so run them with `cargo test --all-features`. `tests/aws.rs` makes DynamoDB calls in an application, answered by the fake: signed for the region, sent to LocalStack's endpoint, and a call outside the application. Three more calls go to a server on `127.0.0.1` instead of a fake: one with Laravel's HTTP client, one with `AWS_HTTP_CLIENT=sdk` from outside the application, and one from a client built with `sdk_http_client()`. `tests/tracing.rs` checks the spans of a call, and `tests/span_filter.rs` the filter for the SDK's inner spans. Nothing in them reaches AWS.

## What's reused from Laravel Rust

- **Laravel's HTTP client** (`laravel::http::client`), for every AWS request: its spans, its debug log lines, its fakes and its connections. The requests use a `Client::new()` of this crate's own, not the application's registered `Client`, so the application's `before_sending` hooks never see them. A hook runs after the SDK has signed the request, so a header, body or URL it changed would break the signature, and a token it adds for another API would go to AWS. The client follows no redirects and never retries, because the AWS SDK does both itself, and it keeps the SDK's connect and read timeouts.
- **`laravel::config::queue::AwsCredentials`**, the access key type of Laravel's SQS config, whose `Debug` output leaves the secret out.
- **The configuration, container and console**: a derived `Section`, a singleton, and a `#[command]`.

Laravel Rust's own AWS setup is private: the S3 disk, SQS queue and SES mailer each build their `SdkConfig` in crate-private code, with a client of their own that bypasses Laravel's HTTP client, so their calls aren't traced and can't be faked. This crate repeats what they do: `aws_config::defaults` with the same `aws-config` features, `AWS_DEFAULT_REGION` before the SDK's own region, a static key only when both halves are set, and the default chain otherwise. Their endpoint variables differ by driver: SQS reads `AWS_ENDPOINT_URL_SQS`, SES reads `AWS_ENDPOINT_URL_SESV2`, and the S3 disk reads `AWS_ENDPOINT` and `AWS_USE_PATH_STYLE_ENDPOINT`, as Laravel for PHP does. The S3 disk also defaults its region to `us-east-1`, where SQS, SES and this crate leave it to the SDK.

## Limits

With Laravel's HTTP client, the default, which [the SDK's own](#the-sdks-http-client) lifts:

- AWS calls work inside the application, as Laravel's HTTP client does: while it handles a request or runs a command, job or scheduled task, and in `Application::scope`. A call in a task started with `tokio::spawn` fails with an error that says so. Start it with `laravel::task::spawn` instead.
- A streaming request body, such as an S3 upload from a file, is read into memory before it's sent. Upload large objects in parts. Response bodies stream.
- Laravel's client parses each URL, which resolves `.` and `..` path segments, so an S3 key with such a segment fails its signature.
- A header the SDK sets twice keeps only its last value.

With either client, variables given only to the application's builder, with `with_env`, reach the variables in the table above, but not the ones the AWS SDK reads itself.

## License

MIT. See [LICENSE](LICENSE).
