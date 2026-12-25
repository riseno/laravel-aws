# laravel-aws API reference

Every public item of laravel-aws, the variables it reads, its features and its errors. The [README](../README.md) shows how to use them, and [docs.rs](https://docs.rs/laravel-aws) has each item's documentation.

- [Provider](#provider)
- [Aws](#aws)
- [Helpers](#helpers)
- [PendingRole](#pendingrole)
- [Features](#features)
- [Configuration](#configuration)
- [AwsHttpClient](#awshttpclient)
- [The aws:whoami command](#the-awswhoami-command)
- [Errors](#errors)
- [HTTP clients](#http-clients)
- [Tracing](#tracing)
- [What's reused from Laravel Rust](#whats-reused-from-laravel-rust)

## Provider

`AwsServiceProvider` reads [`AwsConfig`](#configuration), registers `Aws` as a singleton, and registers the `aws:whoami` command. The shared `SdkConfig` is loaded the first time `Aws` is resolved, so an application that never calls AWS never looks for credentials.

```rust
providers.add(laravel_aws::AwsServiceProvider);
```

## Aws

The application's AWS clients, which share one `SdkConfig`. Take it as `Inject<Aws>`, or with `laravel::resolve::<Aws>()`.

| Method | Returns | What it does |
| --- | --- | --- |
| `config()` | `&SdkConfig` | The config every client starts from, for a client this crate doesn't keep, such as a second S3 client for another region. |
| `client(new)` | `C` | The client of type `C`, which `new(&SdkConfig) -> C` builds the first time. Later calls return a clone of that client, whatever `new` they pass. |
| `bedrockruntime()`, `cloudfront()`, `cloudwatch()`, `cloudwatchlogs()`, `dynamodb()`, `eventbridge()`, `kms()`, `lambda()`, `s3()`, `secretsmanager()`, `sesv2()`, `sns()`, `sqs()`, `ssm()` | `aws_sdk_<service>::Client` | The service's client, with its [feature](#features). |
| `sts()` | `aws_sdk_sts::Client` | STS's client, always there. |
| `assume_role(arn)` | [`PendingRole<'_>`](#pendingrole) | The role `arn` in another account, which the application's credentials assume. |

A packaged service's method keeps its client in the same place as `client`, under the client's type, so each returns whichever client of its type was built first.

## Helpers

Functions at the crate root, for code that has no `Aws` at hand. Each resolves `Aws` from the container and calls its method of the same name, so it fails when `AwsServiceProvider` isn't registered, and panics outside the application, as `laravel::resolve` does.

| Function | Returns |
| --- | --- |
| `client(new)` | `laravel::Result<C>`, as `Aws::client` |
| `bedrockruntime()` … `ssm()`, `sts()` | `laravel::Result<Client>`, the client `Aws`'s method of that name returns, each with its feature |
| `assume_role(arn)` | `PendingRole<'static>`, as `Aws::assume_role`, which resolves `Aws` when it's awaited |

`sdk_http_client()` returns a `SharedHttpClient`, the AWS SDK's own [HTTP client](#http-clients), for a service's config builder. Each call returns a client with connections of its own.

## PendingRole

A role in another account, from `aws.assume_role(arn)` or `laravel_aws::assume_role(arn)`. Awaiting it returns `laravel::Result<Arc<Aws>>`: that account's `Aws`, whose config and clients sign with the role's credentials. Built on aws-config's `AssumeRoleProvider`.

| Method | Default | What it sets |
| --- | --- | --- |
| `external_id(id)` | None | The external ID of the trust policy's `sts:ExternalId` condition. |
| `session_name(name)` | `assume-role-provider-` and the time in milliseconds | The session's name, which the role's account sees in CloudTrail. |
| `duration(Duration)` | An hour | How long each set of credentials lasts, from 15 minutes to the role's maximum session duration. |
| `region(region)` | The application's | The region of the role's clients, and of the STS endpoint that assumes it. |

- The role is assumed the first time one of its clients calls AWS, with the application's own credentials and HTTP client, and its credentials are refreshed in the 10 seconds or so before they expire, as the AWS SDK refreshes any.
- Each distinct ARN, external ID, session name, duration and region is one `Aws`, kept for the life of the process: awaiting it again returns the same one, so every request and job shares its clients and credentials. Each has an identity cache of its own, so two external IDs never share credentials, and the application's cache, which keeps 64 sets at most, isn't crowded.
- Awaiting it fails only when `laravel_aws::assume_role` can't resolve `Aws`, because `AwsServiceProvider` isn't registered. AWS's refusals come from the role's clients, as [Errors](#errors) lists.

## Features

None is on by default. Each feature compiles one `aws-sdk-*` crate, without its default features, so without the SDK's own HTTP client, which this crate replaces. Each has `rt-tokio`, for `ByteStream::from_path`, and S3 also has `sigv4a`, for Multi-Region Access Points, and `http-1x`. The crate is re-exported under the feature's name, such as `laravel_aws::s3::types::Bucket`.

| Feature | Service | Re-export | Crate |
| --- | --- | --- | --- |
| `bedrockruntime` | Amazon Bedrock Runtime | `laravel_aws::bedrockruntime` | `aws-sdk-bedrockruntime` 1 |
| `cloudfront` | Amazon CloudFront | `laravel_aws::cloudfront` | `aws-sdk-cloudfront` 1 |
| `cloudwatch` | Amazon CloudWatch | `laravel_aws::cloudwatch` | `aws-sdk-cloudwatch` 1 |
| `cloudwatchlogs` | Amazon CloudWatch Logs | `laravel_aws::cloudwatchlogs` | `aws-sdk-cloudwatchlogs` 1 |
| `dynamodb` | Amazon DynamoDB | `laravel_aws::dynamodb` | `aws-sdk-dynamodb` 1 |
| `eventbridge` | Amazon EventBridge | `laravel_aws::eventbridge` | `aws-sdk-eventbridge` 1 |
| `kms` | AWS KMS | `laravel_aws::kms` | `aws-sdk-kms` 1 |
| `lambda` | AWS Lambda | `laravel_aws::lambda` | `aws-sdk-lambda` 1 |
| `s3` | Amazon S3 | `laravel_aws::s3` | `aws-sdk-s3` 1 |
| `secretsmanager` | AWS Secrets Manager | `laravel_aws::secretsmanager` | `aws-sdk-secretsmanager` 1 |
| `sesv2` | Amazon SES | `laravel_aws::sesv2` | `aws-sdk-sesv2` 1 |
| `sns` | Amazon SNS | `laravel_aws::sns` | `aws-sdk-sns` 1 |
| `sqs` | Amazon SQS | `laravel_aws::sqs` | `aws-sdk-sqs` 1 |
| `ssm` | AWS Systems Manager | `laravel_aws::ssm` | `aws-sdk-ssm` 1 |
| *none* | AWS STS | `laravel_aws::sts` | `aws-sdk-sts` 1.129, which `aws-config` already depends on, for assumed roles and web identity |

docs.rs builds with `s3`, `sqs`, `sesv2`, `dynamodb`, `sns` and `secretsmanager`: checking all 14 SDK crates at once runs out of its memory.

## Configuration

`AwsConfig` is a configuration section. Set its fields in `with_config` to override the environment. Its `Debug` output leaves the secret out.

| Variable | Field | Default | What it sets |
| --- | --- | --- | --- |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | `credentials: Option<AwsCredentials>` | `None` | The access key every client signs with, when both are set. Otherwise the AWS SDK's default credential chain finds one. |
| `AWS_SESSION_TOKEN` | `credentials` | `None` | The session token of temporary credentials. |
| `AWS_DEFAULT_REGION`, or `AWS_REGION` | `region: Option<String>` | `None` | The region. `AWS_DEFAULT_REGION` wins, as it does for Laravel's own drivers. Without either, the AWS SDK reads the profile's or the instance's. |
| `AWS_ENDPOINT_URL` | `endpoint: Option<String>` | `None` | The endpoint of every service, such as LocalStack's `http://localhost:4566`. |
| `AWS_HTTP_CLIENT` | `http_client: AwsHttpClient` | `laravel` | The HTTP client every client sends its requests with: `laravel` or `sdk`. |

The AWS SDK reads every other variable itself, from the process's environment, which `Application::run` loads `.env` into. Among them:

| Variable | What it sets |
| --- | --- |
| `AWS_ENDPOINT_URL_<SERVICE>`, such as `AWS_ENDPOINT_URL_DYNAMODB` | One service's endpoint, which wins over `AWS_ENDPOINT_URL`. The profile can set it too. |
| `AWS_PROFILE`, `AWS_CONFIG_FILE`, `AWS_SHARED_CREDENTIALS_FILE` | The profile and the files it's read from. |
| `AWS_MAX_ATTEMPTS`, `AWS_RETRY_MODE` | The SDK's retries. |

## AwsHttpClient

The HTTP client that sends the AWS SDK's requests. `AWS_HTTP_CLIENT` is parsed in any letter case.

| Variant | `AWS_HTTP_CLIENT` | What it sends with |
| --- | --- | --- |
| `Laravel`, the default | `laravel` | [Laravel's HTTP client](#http-clients) |
| `Sdk` | `sdk` | The AWS SDK's own, as `sdk_http_client()` builds it |

Any other value is a configuration problem, "`` `curl` isn't one of: laravel, sdk ``", and the field keeps `Laravel`.

## The aws:whoami command

`cargo run -- aws:whoami` calls STS `GetCallerIdentity`, which needs no permission, with the application's credentials. It costs no extra dependency, since `aws-config` already depends on STS.

| Outcome | Output | Exit code |
| --- | --- | --- |
| The credentials work | `Account: 123456789012` and `ARN: arn:aws:iam::123456789012:user/alice` | `0` |
| They don't, or no credentials are found | `The AWS credentials couldn't be checked: ` and the SDK's error, such as `InvalidClientTokenId`, on stderr | `1` |

## Errors

The clients return the SDK's own errors. Print them with the SDK crate's `error::DisplayErrorContext`, such as `laravel_aws::sts::error::DisplayErrorContext`, for the cause.

| When | Error |
| --- | --- |
| A helper is called and `AwsServiceProvider` isn't registered | The container's resolve error, as a `laravel::Error`. |
| A call with Laravel's HTTP client outside the application, such as in a task started with `tokio::spawn` | A connector error: "laravel-aws sends AWS requests with Laravel's HTTP client, which works only inside the application: while it handles a request or runs a command or job, in `Application::scope`, or in a task spawned with `laravel::task::spawn`". It isn't retried. |
| Laravel's client times out | A timeout connector error, which the SDK retries. |
| Laravel's client can't connect | An I/O connector error, which the SDK retries. |
| Any other failure of Laravel's client, such as a request no fake answers with `prevent_stray_requests` on | A connector error that isn't retried. |
| An assumed role's client calls AWS and STS refuses the role with `AccessDenied`, as it does for a trust policy that doesn't allow the application or an external ID that doesn't match | A credentials error: "AWS refused to let the application assume the role `arn`: check that the role's trust policy allows the application's own identity, which `aws:whoami` prints, to call `sts:AssumeRole`, and that the external ID given to `external_id` matches the policy's `sts:ExternalId` condition", with STS's error as its source. |
| An assumed role's client calls AWS and the application has no credentials of its own, or STS refuses them | A credentials error: "the application has no working AWS credentials of its own to assume the role `arn` with: set `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, or give the application a role, such as an instance or task role, and check what it signs with using `aws:whoami`", with the cause as its source. |
| Any other failure to assume a role, such as a duration longer than the role allows | aws-config's credentials error, with STS's message. |

## HTTP clients

**Laravel's**, the default, sends each request with `laravel::http::client`:

- It's a `Client::new()` of this crate's own, not the application's registered `Client`, so the application's `before_sending` hooks never see the requests. A hook runs after the SDK has signed the request, so a header, body or URL it changed would break the signature, and a token it adds for another API would go to AWS.
- It follows no redirects and never retries, because the AWS SDK does both itself. It keeps the SDK's connect and read timeouts, with one client, and its connections, for each connect timeout.
- A request with a body has the SDK's `content-type`, or `binary/octet-stream` without one.
- `client::fake()` answers its requests, and each attempt is an `http_client` span, within the application only. The README's [Limits](../README.md#limits) has what it can't send.

**The SDK's own**, from `sdk_http_client()` or `AWS_HTTP_CLIENT=sdk`, is hyper with rustls and `ring`, as Laravel's S3, SQS and SES drivers build it. Its requests stream their bodies and go out as the SDK signed them, from anywhere, but `client::fake()` doesn't answer them and they have no `http_client` span.

## Tracing

| Span | Level | From | Attributes |
| --- | --- | --- | --- |
| The operation, such as `DynamoDB.ListTables` | `debug` | The AWS SDK | `rpc.service`, `rpc.method`, `rpc.system` |
| About ten inner spans, such as `try_op`, `try_attempt`, `serialization` and `orchestrate_endpoint` | `debug` | The AWS SDK's `aws_*` crates | |
| `http_client`, one for each attempt | `debug` | Laravel's HTTP client | The method, the URL and the status |

With Laravel's `opentelemetry` feature, the `http_client` span adds its `traceparent` header after the SDK has signed the request, so the signature doesn't cover it. A client on the SDK's own HTTP client has no `http_client` span.

## What's reused from Laravel Rust

- **Laravel's HTTP client** (`laravel::http::client`), for every AWS request: its spans, its debug log lines, its fakes and its connections.
- **`laravel::config::queue::AwsCredentials`**, the access key type of Laravel's SQS config, whose `Debug` output leaves the secret out.
- **The configuration, container and console**: a derived `Section`, a singleton, and a `#[command]`.

Laravel Rust's own AWS setup is private: the S3 disk, SQS queue and SES mailer each build their `SdkConfig` in crate-private code, with a client of their own that bypasses Laravel's HTTP client, so their calls aren't traced and can't be faked. This crate repeats what they do: `aws_config::defaults` with the same `aws-config` features, `AWS_DEFAULT_REGION` before the SDK's own region, a static key only when both halves are set, and the default chain otherwise.

| | Its own endpoint variable | Its region without one |
| --- | --- | --- |
| Laravel's SQS queue | `AWS_ENDPOINT_URL_SQS` | The SDK's |
| Laravel's SES mailer | `AWS_ENDPOINT_URL_SESV2` | The SDK's |
| Laravel's S3 disk | `AWS_ENDPOINT`, with `AWS_USE_PATH_STYLE_ENDPOINT`, as Laravel for PHP | `us-east-1` |
| This crate | `AWS_ENDPOINT_URL`, or the SDK's `AWS_ENDPOINT_URL_<SERVICE>` | The SDK's |
