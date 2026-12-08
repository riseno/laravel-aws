//! The provider inside an application, with its AWS requests answered by Laravel's HTTP fake or
//! a server on this machine.

mod common;

use aws_sdk_dynamodb::config::Builder;
use aws_sdk_dynamodb::error::DisplayErrorContext;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_aws::Aws;

use common::{app, configure, signed_for, tables};

fn localstack() -> Application {
    configure()
        .with_env("AWS_ENDPOINT_URL", "http://localhost:4566")
        .create()
}

#[laravel::test(app = app)]
async fn a_client_signs_for_the_region_and_sends_through_laravels_http_client() {
    let http = client::fake()
        .with("dynamodb.eu-west-1.amazonaws.com/*", tables())
        .prevent_stray_requests();

    let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new)
        .await
        .unwrap();
    let output = dynamodb.list_tables().send().await.unwrap();

    assert_eq!(output.table_names(), ["users"]);
    http.assert_sent_count(1).assert_sent(|request| {
        request.url() == "https://dynamodb.eu-west-1.amazonaws.com/"
            && request.header("x-amz-target") == Some("DynamoDB_20120810.ListTables")
            && signed_for(request, "eu-west-1", "dynamodb")
    });
}

#[laravel::test(app = localstack)]
async fn aws_endpoint_url_sends_the_calls_to_localstack() {
    let http = client::fake()
        .with("localhost:4566/*", tables())
        .prevent_stray_requests();

    let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new)
        .await
        .unwrap();
    dynamodb.list_tables().send().await.unwrap();

    http.assert_sent(|request| {
        request.url() == "http://localhost:4566/" && signed_for(request, "eu-west-1", "dynamodb")
    });
}

/// A server on this machine that answers one request with `response`, and returns the request.
fn serve_once(response: &'static str) -> (String, std::thread::JoinHandle<String>) {
    use std::io::{BufRead, BufReader, Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let (mut request, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
            request.push_str(&line);
            if line == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        request.push_str(&String::from_utf8(body).unwrap());
        reader.into_inner().write_all(response.as_bytes()).unwrap();

        request
    });

    (url, server)
}

/// DynamoDB's answer to `ListTables`, as the server sends it.
const TABLES: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/x-amz-json-1.0\r\n\
                      content-length: 24\r\nconnection: close\r\n\r\n{\"TableNames\":[\"users\"]}";

#[laravel::test]
async fn a_call_that_isnt_faked_goes_over_the_network() {
    let (url, server) = serve_once(TABLES);
    let app = configure().with_env("AWS_ENDPOINT_URL", url).create();

    let output = app
        .scope(async || {
            let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new)
                .await
                .unwrap();
            dynamodb.list_tables().send().await.unwrap()
        })
        .await;

    assert_eq!(output.table_names(), ["users"]);
    let request = server.join().unwrap();
    assert!(request.starts_with("POST / HTTP/1.1\r\n"), "{request}");
    assert!(
        request.contains("x-amz-target: DynamoDB_20120810.ListTables\r\n"),
        "{request}"
    );
    assert!(
        request.contains("/eu-west-1/dynamodb/aws4_request"),
        "{request}"
    );
    assert!(request.ends_with("\r\n\r\n{}"), "{request}");
}

#[laravel::test]
async fn aws_http_client_sdk_sends_every_call_with_the_sdks_own_client() {
    let (url, server) = serve_once(TABLES);
    let app = configure()
        .with_env("AWS_HTTP_CLIENT", "sdk")
        .with_env("AWS_ENDPOINT_URL", url)
        .create();

    // Outside the application, where Laravel's HTTP client refuses to send.
    let dynamodb = app
        .resolve::<Aws>()
        .await
        .client(aws_sdk_dynamodb::Client::new);
    let output = dynamodb.list_tables().send().await.unwrap();

    assert_eq!(output.table_names(), ["users"]);
    let request = server.join().unwrap();
    assert!(
        request.contains("/eu-west-1/dynamodb/aws4_request"),
        "{request}"
    );
}

#[laravel::test]
async fn one_client_can_send_with_the_sdks_own_client() {
    let (url, server) = serve_once(TABLES);
    let app = configure().with_env("AWS_ENDPOINT_URL", url).create();

    let output = app
        .scope(async || {
            let http = client::fake().prevent_stray_requests();
            let dynamodb = laravel_aws::client(|config| {
                aws_sdk_dynamodb::Client::from_conf(
                    Builder::from(config)
                        .http_client(laravel_aws::sdk_http_client())
                        .build(),
                )
            })
            .await
            .unwrap();
            let output = dynamodb.list_tables().send().await.unwrap();

            http.assert_nothing_sent();
            output
        })
        .await;

    assert_eq!(output.table_names(), ["users"]);
    let request = server.join().unwrap();
    assert!(
        request.contains("/eu-west-1/dynamodb/aws4_request"),
        "{request}"
    );
}

#[laravel::test]
async fn a_call_outside_the_application_fails_instead_of_panicking() {
    let aws = app().resolve::<Aws>().await;
    let dynamodb = aws.client(aws_sdk_dynamodb::Client::new);

    let error = dynamodb.list_tables().send().await.unwrap_err();

    let message = DisplayErrorContext(&error).to_string();
    assert!(
        message.contains("works only inside the application"),
        "{message}"
    );
}

const CALLER: &str = r#"<GetCallerIdentityResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <GetCallerIdentityResult>
    <Arn>arn:aws:iam::123456789012:user/alice</Arn>
    <UserId>AIDAEXAMPLE</UserId>
    <Account>123456789012</Account>
  </GetCallerIdentityResult>
  <ResponseMetadata><RequestId>4f2a9c1e-0000-4000-8000-000000000000</RequestId></ResponseMetadata>
</GetCallerIdentityResponse>"#;

const INVALID_TOKEN: &str = r#"<ErrorResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <Error>
    <Type>Sender</Type>
    <Code>InvalidClientTokenId</Code>
    <Message>The security token included in the request is invalid.</Message>
  </Error>
  <RequestId>4f2a9c1e-0000-4000-8000-000000000001</RequestId>
</ErrorResponse>"#;

#[laravel::test(app = app)]
async fn whoami_prints_the_account_and_arn_of_the_credentials(app: Application) {
    let http = client::fake()
        .with(
            "sts.eu-west-1.amazonaws.com/*",
            client::response()
                .header("content-type", "text/xml")
                .body(CALLER),
        )
        .prevent_stray_requests();

    app.command("aws:whoami")
        .await
        .assert_successful()
        .assert_output_contains("Account: 123456789012")
        .assert_output_contains("ARN: arn:aws:iam::123456789012:user/alice");
    http.assert_sent(|request| {
        String::from_utf8_lossy(request.body()).contains("Action=GetCallerIdentity")
            && signed_for(request, "eu-west-1", "sts")
    });
}

#[laravel::test(app = app)]
async fn whoami_fails_when_aws_refuses_the_credentials(app: Application) {
    let _http = client::fake().with(
        "*",
        client::response()
            .status(403)
            .header("content-type", "text/xml")
            .body(INVALID_TOKEN),
    );

    app.command("aws:whoami")
        .await
        .assert_failed()
        .assert_error_output_contains("InvalidClientTokenId");
}
