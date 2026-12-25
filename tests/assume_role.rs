//! Roles in another account in an application, with STS answered by Laravel's HTTP fake.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use aws_smithy_types::DateTime;
use aws_smithy_types::date_time::Format;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::task;
use laravel_aws::sts::error::DisplayErrorContext;

use common::{app, caller, signed_for};

const ROLE: &str = "arn:aws:iam::444455556666:role/reqit";

const HOUR: Duration = Duration::from_secs(3600);

/// STS answering `AssumeRole` with `assume`, given the request's body, and `GetCallerIdentity`.
fn sts(assume: impl Fn(&str) -> FakeResponse + Send + Sync + 'static) -> HttpFake {
    client::fake()
        .with("*", move |request: &Request| {
            let body = String::from_utf8_lossy(request.body());
            if body.contains("Action=AssumeRole") {
                assume(&body)
            } else {
                caller()
            }
        })
        .prevent_stray_requests()
}

/// STS's answer to `AssumeRole`: credentials with the access key `key`, which last `lifetime`.
fn assumed(key: &str, lifetime: Duration) -> FakeResponse {
    let expiration = DateTime::from(SystemTime::now() + lifetime)
        .fmt(Format::DateTime)
        .unwrap();

    client::response()
        .header("content-type", "text/xml")
        .body(format!(
            r#"<AssumeRoleResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <AssumeRoleResult>
    <Credentials>
      <AccessKeyId>{key}</AccessKeyId>
      <SecretAccessKey>assumed-secret</SecretAccessKey>
      <SessionToken>assumed-token</SessionToken>
      <Expiration>{expiration}</Expiration>
    </Credentials>
    <AssumedRoleUser>
      <AssumedRoleId>AROAEXAMPLE:reqit</AssumedRoleId>
      <Arn>arn:aws:sts::444455556666:assumed-role/reqit/reqit</Arn>
    </AssumedRoleUser>
  </AssumeRoleResult>
  <ResponseMetadata><RequestId>4f2a9c1e-0000-4000-8000-000000000002</RequestId></ResponseMetadata>
</AssumeRoleResponse>"#
        ))
}

/// The bodies of the `AssumeRole` requests sent.
fn assume_roles(http: &HttpFake) -> Vec<String> {
    http.sent()
        .iter()
        .map(|request| String::from_utf8_lossy(request.body()).into_owned())
        .filter(|body| body.contains("Action=AssumeRole"))
        .collect()
}

/// Whether a `GetCallerIdentity` request was signed with the assumed access key `key`.
fn called_with(http: &HttpFake, key: &str) -> bool {
    http.sent().iter().any(|request| {
        String::from_utf8_lossy(request.body()).contains("Action=GetCallerIdentity")
            && request
                .header("authorization")
                .is_some_and(|authorization| authorization.contains(&format!("Credential={key}/")))
            && request.header("x-amz-security-token") == Some("assumed-token")
    })
}

#[laravel::test(app = app)]
async fn a_role_is_assumed_once_with_the_applications_credentials() {
    let http = sts(|_| assumed("ASIATENANT", HOUR));

    let role = laravel_aws::assume_role(ROLE)
        .external_id("tenant-a")
        .session_name("reqit")
        .await
        .unwrap();
    role.sts().get_caller_identity().send().await.unwrap();
    // The application's region, given or not, is the same role.
    let again = laravel_aws::assume_role(ROLE)
        .external_id("tenant-a")
        .session_name("reqit")
        .region("eu-west-1")
        .await
        .unwrap();
    again.sts().get_caller_identity().send().await.unwrap();

    assert!(Arc::ptr_eq(&role, &again));
    let assumed = assume_roles(&http);
    assert_eq!(assumed.len(), 1, "{assumed:#?}");
    assert!(
        assumed[0].contains("RoleArn=arn%3Aaws%3Aiam%3A%3A444455556666%3Arole%2Freqit")
            && assumed[0].contains("ExternalId=tenant-a")
            && assumed[0].contains("RoleSessionName=reqit"),
        "{assumed:#?}"
    );
    http.assert_sent(|request| {
        String::from_utf8_lossy(request.body()).contains("Action=AssumeRole")
            && signed_for(request, "eu-west-1", "sts")
    });
    assert!(called_with(&http, "ASIATENANT"));
}

#[laravel::test(app = app)]
async fn each_external_id_gets_credentials_of_its_own() {
    let http = sts(|body| {
        if body.contains("ExternalId=tenant-a") {
            assumed("ASIATENANTA", HOUR)
        } else {
            assumed("ASIATENANTB", HOUR)
        }
    });

    let a = laravel_aws::assume_role(ROLE)
        .external_id("tenant-a")
        .await
        .unwrap();
    let b = laravel_aws::assume_role(ROLE)
        .external_id("tenant-b")
        .await
        .unwrap();
    a.sts().get_caller_identity().send().await.unwrap();
    b.sts().get_caller_identity().send().await.unwrap();

    assert!(!Arc::ptr_eq(&a, &b));
    assert_eq!(assume_roles(&http).len(), 2);
    assert!(called_with(&http, "ASIATENANTA"));
    assert!(called_with(&http, "ASIATENANTB"));
}

#[laravel::test(app = app)]
async fn credentials_are_refreshed_before_they_expire() {
    let keys = AtomicUsize::new(0);
    // Within the 10 seconds before expiry when the SDK refreshes.
    let http = sts(move |_| {
        let key = keys.fetch_add(1, Ordering::SeqCst);
        assumed(&format!("ASIAKEY{key}"), Duration::from_secs(5))
    });

    let role = laravel_aws::assume_role(ROLE)
        .external_id("tenant-a")
        .await
        .unwrap();
    role.sts().get_caller_identity().send().await.unwrap();
    role.sts().get_caller_identity().send().await.unwrap();

    assert_eq!(assume_roles(&http).len(), 2);
    assert!(called_with(&http, "ASIAKEY0"));
    assert!(called_with(&http, "ASIAKEY1"));
}

#[laravel::test(app = app)]
async fn calls_at_once_share_one_assumed_role() {
    let http = sts(|_| assumed("ASIATENANT", HOUR));

    task::map(0..8, 8, async |_| {
        let role = laravel_aws::assume_role(ROLE)
            .external_id("tenant-a")
            .await?;
        role.sts().get_caller_identity().send().await?;

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();

    assert_eq!(assume_roles(&http).len(), 1);
}

#[laravel::test(app = app)]
async fn a_refused_role_says_to_check_its_trust_policy_and_external_id() {
    let _http = sts(|_| {
        client::response()
            .status(403)
            .header("content-type", "text/xml")
            .body(
                r#"<ErrorResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <Error>
    <Type>Sender</Type>
    <Code>AccessDenied</Code>
    <Message>User: arn:aws:iam::123456789012:user/alice is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::444455556666:role/reqit</Message>
  </Error>
  <RequestId>4f2a9c1e-0000-4000-8000-000000000003</RequestId>
</ErrorResponse>"#,
            )
    });

    let role = laravel_aws::assume_role(ROLE)
        .external_id("wrong")
        .await
        .unwrap();
    let error = role.sts().get_caller_identity().send().await.unwrap_err();

    let message = DisplayErrorContext(&error).to_string();
    assert!(
        message.contains(
            "AWS refused to let the application assume the role \
             `arn:aws:iam::444455556666:role/reqit`: check that the role's trust policy"
        ) && message.contains("`sts:ExternalId` condition")
            && message.contains("is not authorized to perform: sts:AssumeRole"),
        "{message}"
    );
}
