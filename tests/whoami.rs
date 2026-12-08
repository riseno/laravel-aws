//! `aws:whoami` in an application, with STS answered by Laravel's HTTP fake.

mod common;

use laravel::http::client;
use laravel::testing::prelude::*;

use common::{app, signed_for};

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
