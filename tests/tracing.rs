//! The spans of an AWS call. Alone in its test binary, since `tracing` caches which spans are on
//! across threads, and tests on other threads would switch the SDK's spans off.

mod common;

use laravel::http::client;
use tracing_subscriber::layer::SubscriberExt;

use common::{Spans, app, tables};

#[laravel::test(app = app)]
async fn each_call_is_a_span_around_its_http_request() {
    let spans = Spans::default();
    let _subscriber =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(spans.clone()));
    let _http = client::fake().with("*", tables());

    let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new)
        .await
        .unwrap();
    dynamodb.list_tables().send().await.unwrap();

    let spans = spans.paths();
    assert!(
        spans
            .iter()
            .any(|path| path.contains("DynamoDB.ListTables > ") && path.ends_with(" > http_client")),
        "{spans:#?}"
    );
}
