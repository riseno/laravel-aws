//! The spans of an AWS call. Alone in its test binary, since `tracing` caches which spans are on
//! across threads, and tests on other threads would switch the SDK's spans off.

mod common;

use std::sync::{Arc, Mutex};

use laravel::http::client;
use tracing::Subscriber;
use tracing::span::{Attributes, Id};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

use common::{app, tables};

/// Each span that opens, as the path of span names to it, such as `invoke > http_client`.
#[derive(Clone, Default)]
struct Spans(Arc<Mutex<Vec<String>>>);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, _attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let span = context.span(id).expect("the span just opened");
        let path: Vec<_> = span.scope().from_root().map(|span| span.name()).collect();

        self.0.lock().unwrap().push(path.join(" > "));
    }
}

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

    let spans = spans.0.lock().unwrap();
    assert!(
        spans
            .iter()
            .any(|path| path.contains("DynamoDB.ListTables > ") && path.ends_with(" > http_client")),
        "{spans:#?}"
    );
}
