//! The README's filter for the AWS SDK's inner spans, around a layer that takes every `debug` span,
//! as Laravel's OpenTelemetry exporter does. Alone in its test binary, for the reason
//! `tests/tracing.rs` is.

mod common;

use laravel::http::client;
use tracing::Level;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;

use common::{Spans, app, tables};

#[laravel::test(app = app)]
async fn the_readme_filter_keeps_only_the_operation_and_its_http_requests() {
    let spans = Spans::default();
    let aws_operations_only = filter_fn(|metadata| {
        !metadata.is_span()
            || !metadata.target().starts_with("aws_")
            || metadata.target().starts_with("aws_sdk_")
    });
    let exporter = spans.clone().with_filter(filter_fn(|metadata| {
        metadata.is_span() && *metadata.level() <= Level::DEBUG
    }));
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::registry()
            .with(aws_operations_only)
            .with(exporter),
    );
    let _http = client::fake().with("*", tables());

    let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new)
        .await
        .unwrap();
    dynamodb.list_tables().send().await.unwrap();

    assert_eq!(
        spans.paths(),
        ["DynamoDB.ListTables", "DynamoDB.ListTables > http_client"]
    );
}
