# laravel-aws

Any [AWS SDK for Rust](https://github.com/awslabs/aws-sdk-rust) client in [Laravel Rust](https://laravel.com/rust), the counterpart of [aws/aws-sdk-php-laravel](https://github.com/aws/aws-sdk-php-laravel) for PHP. Laravel Rust's S3 disk, SQS queue and SES mailer each build an AWS client of their own, which an application can't reach. This crate gives the application one shared `SdkConfig`, read from the same variables as those drivers, and a client of any `aws-sdk-*` crate built from it. Every AWS request goes through Laravel's HTTP client, so it shows up in Laravel's tracing and `client::fake()` answers it in tests.

Requires Rust 1.99 or newer and `laravel-rust` 0.2.0. The crate isn't on crates.io yet, so add it from git, with the SDK crates of the services you call:

```toml
laravel-aws = { git = "https://github.com/riseno/laravel-aws" }
aws-sdk-dynamodb = { version = "1", default-features = false }
```

Turn the SDK crates' default features off: this crate brings the HTTP client, and their default one adds hyper and the `aws-lc-rs` C library. Add `rt-tokio` back for `ByteStream::from_path`, and `sigv4a` for S3 Multi-Region Access Points.

Then register the provider in `src/app.rs`:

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

Pass the SDK crate's `Client::new` to `laravel_aws::client`, from anywhere in the application:

```rust
let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new).await?;
let tables = dynamodb.list_tables().send().await?;
```

Or take the `Aws` service as an argument of a handler, a command or a job, and ask it:

```rust
use laravel::container::Inject;
use laravel_aws::Aws;

async fn publish(aws: Inject<Aws>) -> laravel::Result<()> {
    let sns = aws.client(aws_sdk_sns::Client::new);
    sns.publish().topic_arn("arn:aws:sns:eu-west-1:123456789012:orders").message("shipped").send().await?;

    Ok(())
}
```

Each type of client is built once, the first time it's asked for, and later calls return a clone of it. AWS SDK clients are cheap to clone, and every clone shares the connections and the cached credentials.

There's no trait for a crate to build any SDK client with, since each `aws-sdk-*` crate only has its own `Client::new`, so the constructor is the argument.

### One service's settings

The PHP package takes per-service settings in `config/aws.php`. Here, build that service's client from its own config builder, which starts from the shared config:

```rust
use aws_sdk_sesv2::config::{Builder, Region};

let ses = aws.client(|config| {
    aws_sdk_sesv2::Client::from_conf(Builder::from(config).region(Region::new("us-east-1")).build())
});
```

The first call builds the client, so keep this in one function that the application calls. A service's endpoint can also come from `AWS_ENDPOINT_URL_<SERVICE>`, with no code. For a second client of the same type, such as S3 in two regions, build it from `aws.config()` and keep it yourself, since the cache holds one per type.

## LocalStack

Point every client at LocalStack with one variable in `.env`:

```ini
AWS_ENDPOINT_URL=http://localhost:4566
AWS_ACCESS_KEY_ID=test
AWS_SECRET_ACCESS_KEY=test
AWS_DEFAULT_REGION=us-east-1
```

Laravel's own S3 disk, SQS queue and SES mailer load their config with the AWS SDK's loader too, which reads `AWS_ENDPOINT_URL` from the process's environment, and `Application::run` loads `.env` into it. So they go to LocalStack as well, unless a driver's own endpoint is set: `AWS_ENDPOINT` for the S3 disk, `AWS_ENDPOINT_URL_SQS` and `AWS_ENDPOINT_URL_SESV2`. S3 on `localhost` usually needs path-style URLs: `AWS_USE_PATH_STYLE_ENDPOINT=true` for the disk, and S3's own builder for a client of yours:

```rust
let s3 = aws.client(|config| {
    aws_sdk_s3::Client::from_conf(aws_sdk_s3::config::Builder::from(config).force_path_style(true).build())
});
```

## Tracing

The AWS SDK opens a `debug` span for each operation, named after the service and the operation, such as `DynamoDB.ListTables`, with the `rpc.service`, `rpc.method` and `rpc.system` attributes. This crate sends the SDK's requests with Laravel's HTTP client, so each attempt is an `http_client` span inside it, with the method, the URL and the status:

```text
DynamoDB.ListTables > try_op > try_attempt > http_client
```

Laravel's OpenTelemetry exporter exports every `debug` span, so both reach your tracing tool, under the request, job or command that made the call. The SDK's other spans, such as `serialization` and `deserialization`, are exported too. With Laravel's `opentelemetry` feature, the `http_client` span adds its `traceparent` header after the SDK has signed the request, so the signature doesn't cover it.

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

    let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new).await.unwrap();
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

This crate's unit tests sit next to the code they test: the variables, the credentials and the default chain, and the client cache. `tests/aws.rs` makes DynamoDB and STS calls in an application, answered by the fake: signed for the region, sent to LocalStack's endpoint, `aws:whoami` and its failure, a call outside the application, and one call to a server on `127.0.0.1` instead of a fake. `tests/tracing.rs` checks the spans of a call. Nothing in them reaches AWS.

## What's reused from Laravel Rust

- **Laravel's HTTP client** (`laravel::http::client`), for every AWS request: its spans, its debug log lines, its fakes and its connections. A client of its own follows no redirects and never retries, because the AWS SDK does both itself, and it keeps the SDK's connect and read timeouts.
- **`laravel::config::queue::AwsCredentials`**, the access key type of Laravel's SQS config, whose `Debug` output leaves the secret out.
- **The configuration, container and console**: a derived `Section`, a singleton, and a `#[command]`.

Laravel Rust's own AWS setup is private: the S3 disk, SQS queue and SES mailer each build their `SdkConfig` in crate-private code, with a client of their own that bypasses Laravel's HTTP client, so their calls aren't traced and can't be faked. This crate repeats what they do: `aws_config::defaults` with the same `aws-config` features, `AWS_DEFAULT_REGION` before the SDK's own region, a static key only when both halves are set, and the default chain otherwise. Their endpoint variables differ by driver: SQS reads `AWS_ENDPOINT_URL_SQS`, SES reads `AWS_ENDPOINT_URL_SESV2`, and the S3 disk reads `AWS_ENDPOINT` and `AWS_USE_PATH_STYLE_ENDPOINT`, as Laravel for PHP does. The S3 disk also defaults its region to `us-east-1`, where SQS, SES and this crate leave it to the SDK.

## Limits

- AWS calls work inside the application, as Laravel's HTTP client does: while it handles a request or runs a command, job or scheduled task, and in `Application::scope`. A call in a task started with `tokio::spawn` fails with an error that says so. Start it with `laravel::task::spawn` instead.
- A streaming request body, such as an S3 upload from a file, is read into memory before it's sent. Upload large objects in parts. Response bodies stream.
- Laravel's client parses each URL, which resolves `.` and `..` path segments, so an S3 key with such a segment fails its signature.
- Variables given only to the application's builder, with `with_env`, reach the variables in the table above, but not the ones the AWS SDK reads itself.

## License

MIT. See [LICENSE](LICENSE).
