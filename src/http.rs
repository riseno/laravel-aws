use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpClient,
    SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::{HttpRequest, HttpResponse};
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::body::SdkBody;
use http_body::Frame;
use http_body_util::{BodyExt, StreamBody};
use laravel::context::Context;
use laravel::http::client::{self, Client, reqwest};
use laravel::stream::TryStreamExt;
use sync_wrapper::SyncStream;

/// The AWS SDK's own HTTP client, hyper with rustls and `ring`, as Laravel's S3, SQS and SES
/// drivers build it.
///
/// `AWS_HTTP_CLIENT=sdk` sends every client's requests with it. To send only one client's, such as
/// S3's for large uploads, give it to that service's config builder, as here for STS:
///
/// ```no_run
/// use laravel_aws::sts::config::Builder;
/// # fn example(aws: &laravel_aws::Aws) {
///
/// let sts = aws.client(|config| {
///     laravel_aws::sts::Client::from_conf(
///         Builder::from(config)
///             .http_client(laravel_aws::sdk_http_client())
///             .build(),
///     )
/// });
/// # }
/// ```
///
/// Its requests stream their bodies and go out as the SDK signed them, from anywhere, but
/// `client::fake()` doesn't answer them and they have no `http_client` span. Each call returns a
/// client with connections of its own.
pub fn sdk_http_client() -> SharedHttpClient {
    aws_smithy_http_client::Builder::new()
        .tls_provider(Provider::Rustls(CryptoMode::Ring))
        .build_https()
}

/// The AWS SDK's HTTP client: it sends each request with Laravel's, so the request gets an
/// `http_client` span inside the operation's span, and `client::fake()` answers it in tests.
#[derive(Debug, Default)]
pub(crate) struct LaravelHttpClient {
    /// A client for each connect timeout the SDK asks for, since a client keeps its own
    /// connections.
    clients: Mutex<HashMap<Option<Duration>, Client>>,
}

impl HttpClient for LaravelHttpClient {
    fn http_connector(
        &self,
        settings: &HttpConnectorSettings,
        _components: &RuntimeComponents,
    ) -> SharedHttpConnector {
        let connect_timeout = settings.connect_timeout();
        let client = self
            .clients
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(connect_timeout)
            .or_insert_with(|| new_client(connect_timeout))
            .clone();

        SharedHttpConnector::new(Connector {
            client,
            read_timeout: settings.read_timeout(),
        })
    }
}

/// A client that leaves redirects and retries to the AWS SDK, which handles both itself.
fn new_client(connect_timeout: Option<Duration>) -> Client {
    let client = Client::new().configure_transport(|transport| {
        transport
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
    });

    match connect_timeout {
        Some(timeout) => client.connect_timeout(timeout),
        None => client,
    }
}

#[derive(Debug, Clone)]
struct Connector {
    client: Client,
    read_timeout: Option<Duration>,
}

impl HttpConnector for Connector {
    fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
        let connector = self.clone();

        HttpConnectorFuture::new(async move { connector.send(request).await })
    }
}

impl Connector {
    async fn send(self, request: HttpRequest) -> Result<HttpResponse, ConnectorError> {
        // Laravel's HTTP client finds the application, and its fakes, in the task's context.
        if Context::current().is_none() {
            return Err(ConnectorError::user(
                "laravel-aws sends AWS requests with Laravel's HTTP client, which works only inside \
                 the application: while it handles a request or runs a command or job, in \
                 `Application::scope`, or in a task spawned with `laravel::task::spawn`"
                    .into(),
            ));
        }

        let (parts, body) = request
            .try_into_http1x()
            .map_err(|error| ConnectorError::user(error.into()))?
            .into_parts();
        // ponytail: a streaming body, such as an S3 upload from a file, is read into memory, since
        // Laravel's client sends bytes or a file. Upload large objects in parts.
        let body = body
            .collect()
            .await
            .map_err(|error| ConnectorError::other(error, None))?
            .to_bytes();

        // ponytail: Laravel's client parses the URL, which resolves `.` and `..` path segments, so
        // an S3 key with such a segment fails its signature. Fixing it needs a raw-URL option there.
        let mut pending = self.client.request(parts.method, parts.uri.to_string());
        if let Some(timeout) = self.read_timeout {
            pending = pending.timeout(timeout);
        }
        if !body.is_empty() {
            // The SDK's own content type replaces this one below. Without one, S3 assumes it.
            pending = pending.body(body, "binary/octet-stream");
        }
        // A header the SDK sets twice keeps its last value, since `header` replaces.
        for (name, value) in &parts.headers {
            let value = std::str::from_utf8(value.as_bytes())
                .map_err(|error| ConnectorError::user(error.into()))?;
            pending = pending.header(name.as_str(), value);
        }

        let response = pending.stream().await.map_err(connector_error)?;
        let (status, headers) = (response.status(), response.headers().clone());
        let chunks = SyncStream::new(response.chunks().map_ok(Frame::data));
        let mut response = http::Response::new(SdkBody::from_body_1_x(StreamBody::new(chunks)));
        *response.status_mut() = status;
        *response.headers_mut() = headers;

        HttpResponse::try_from(response).map_err(|error| ConnectorError::other(error.into(), None))
    }
}

fn connector_error(error: client::Error) -> ConnectorError {
    if error.is_timeout() {
        ConnectorError::timeout(error.into())
    } else if matches!(error, client::Error::Connection(_)) {
        ConnectorError::io(error.into())
    } else {
        // An invalid request, or one that no fake answers, fails the same way when retried.
        ConnectorError::user(error.into())
    }
}
