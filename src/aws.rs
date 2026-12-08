use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use aws_config::SdkConfig;

/// The application's AWS clients, which share one [`SdkConfig`] read from
/// [`AwsConfig`](crate::AwsConfig).
///
/// [`AwsServiceProvider`](crate::AwsServiceProvider) registers it as a singleton, so a handler
/// or command can take it as `Inject<Aws>`:
///
/// ```no_run
/// use laravel::container::Inject;
/// use laravel_aws::Aws;
///
/// async fn tables(aws: Inject<Aws>) -> laravel::Result<String> {
///     let dynamodb = aws.client(aws_sdk_dynamodb::Client::new);
///     let tables = dynamodb.list_tables().send().await?;
///
///     Ok(tables.table_names().join(", "))
/// }
/// ```
#[derive(Debug)]
pub struct Aws {
    config: SdkConfig,
    clients: Mutex<HashMap<TypeId, Box<dyn Any + Send + Sync>>>,
}

impl Aws {
    pub(crate) fn new(config: SdkConfig) -> Self {
        Self {
            config,
            clients: Mutex::default(),
        }
    }

    /// The config every client starts from, for a client this crate doesn't keep, such as a
    /// second S3 client for another region.
    pub fn config(&self) -> &SdkConfig {
        &self.config
    }

    /// The client of type `C`, which `new` builds from the shared config the first time it's
    /// asked for. Later calls return a clone of that client, whatever `new` they pass.
    ///
    /// Pass any `aws-sdk-*` crate's `Client::new`. To change one service's region, endpoint or
    /// credentials, build its client from the service's own config builder:
    ///
    /// ```no_run
    /// use aws_sdk_dynamodb::config::{Builder, Region};
    /// # fn example(aws: &laravel_aws::Aws) {
    ///
    /// let dynamodb = aws.client(|config| {
    ///     aws_sdk_dynamodb::Client::from_conf(
    ///         Builder::from(config).region(Region::new("eu-west-1")).build(),
    ///     )
    /// });
    /// # }
    /// ```
    pub fn client<C: Clone + Send + Sync + 'static>(&self, new: impl FnOnce(&SdkConfig) -> C) -> C {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);

        clients
            .entry(TypeId::of::<C>())
            .or_insert_with(|| Box::new(new(&self.config)))
            .downcast_ref::<C>()
            .expect("each client is kept under its own type")
            .clone()
    }
}

/// The application's client of type `C`, as [`Aws::client`] returns it.
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// let dynamodb = laravel_aws::client(aws_sdk_dynamodb::Client::new).await?;
/// # Ok(()) }
/// ```
///
/// # Errors
///
/// Fails when [`AwsServiceProvider`](crate::AwsServiceProvider) isn't registered.
///
/// # Panics
///
/// Panics outside the application, as [`laravel::resolve`] does.
pub async fn client<C: Clone + Send + Sync + 'static>(
    new: impl FnOnce(&SdkConfig) -> C,
) -> laravel::Result<C> {
    Ok(laravel::resolve::<Aws>().await?.client(new))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Clone)]
    struct Dynamo(usize);

    #[derive(Clone)]
    struct Sns;

    #[test]
    fn each_type_of_client_is_built_once() {
        let aws = Aws::new(SdkConfig::builder().build());
        let built = AtomicUsize::new(0);
        let new = |_: &SdkConfig| Dynamo(built.fetch_add(1, Ordering::SeqCst));

        assert_eq!(aws.client(new).0, 0);
        assert_eq!(aws.client(new).0, 0);
        assert_eq!(built.load(Ordering::SeqCst), 1);

        aws.client(|_| Sns);
        assert_eq!(aws.client(new).0, 0);
        assert_eq!(built.load(Ordering::SeqCst), 1);
    }
}
