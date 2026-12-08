use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_credential_types::Credentials;
use laravel::config::queue::AwsCredentials;
use laravel::config::{Env, Section};

use crate::http::LaravelHttpClient;

/// The region, endpoint and credentials every client shares, read as Laravel's SQS and SES
/// drivers read them.
///
/// Set fields in `with_config` to override the environment. What this section leaves unset, the
/// AWS SDK finds itself: the region from `AWS_REGION` or the profile, and the credentials from the
/// default chain, such as a profile, an instance or task role, or web identity.
#[derive(Debug, Clone, Section)]
pub struct AwsConfig {
    /// The region, or `None` for the region the AWS SDK finds. `AWS_DEFAULT_REGION` wins over
    /// `AWS_REGION`, as it does for Laravel's own drivers.
    #[env("AWS_DEFAULT_REGION", "AWS_REGION")]
    pub region: Option<String>,
    /// The endpoint of every service, such as LocalStack's `http://localhost:4566`. A
    /// service's own `AWS_ENDPOINT_URL_<SERVICE>`, such as `AWS_ENDPOINT_URL_SQS`, wins over it.
    #[env("AWS_ENDPOINT_URL")]
    pub endpoint: Option<String>,
    /// An access key, or `None` for the AWS SDK's default credential chain. Read from
    /// `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`, when both the key and
    /// the secret are set.
    #[env(with = credentials)]
    pub credentials: Option<AwsCredentials>,
}

impl AwsConfig {
    /// The config every client starts from, which sends its requests with Laravel's HTTP client.
    pub(crate) async fn load(&self) -> SdkConfig {
        let mut loader = aws_config::defaults(BehaviorVersion::latest())
            .http_client(LaravelHttpClient::default());
        if let Some(region) = &self.region {
            loader = loader.region(Region::new(region.clone()));
        }
        if let Some(endpoint) = &self.endpoint {
            loader = loader.endpoint_url(endpoint);
        }
        if let Some(credentials) = &self.credentials {
            loader = loader.credentials_provider(Credentials::new(
                &credentials.key,
                &credentials.secret,
                credentials.token.clone(),
                None,
                "laravel",
            ));
        }

        loader.load().await
    }
}

fn credentials(env: &Env) -> Option<AwsCredentials> {
    env.get::<String>("AWS_ACCESS_KEY_ID")
        .zip(env.get::<String>("AWS_SECRET_ACCESS_KEY"))
        .map(|(key, secret)| AwsCredentials {
            key,
            secret,
            token: env.get("AWS_SESSION_TOKEN"),
        })
}

#[cfg(test)]
mod tests {
    use aws_credential_types::provider::ProvideCredentials;

    use super::*;

    fn read(variables: &[(&str, &str)]) -> AwsConfig {
        AwsConfig::from_env(&Env::from_iter(variables.iter().copied()))
    }

    #[laravel::test]
    async fn the_keys_region_and_endpoint_come_from_the_environment() {
        let config = read(&[
            ("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "test-secret"),
            ("AWS_SESSION_TOKEN", "test-token"),
            ("AWS_DEFAULT_REGION", "eu-west-1"),
            ("AWS_ENDPOINT_URL", "http://localhost:4566"),
        ]);
        let sdk = config.load().await;

        assert_eq!(sdk.region().map(Region::as_ref), Some("eu-west-1"));
        assert_eq!(sdk.endpoint_url(), Some("http://localhost:4566"));
        let credentials = sdk
            .credentials_provider()
            .unwrap()
            .provide_credentials()
            .await
            .unwrap();
        assert_eq!(credentials.access_key_id(), "AKIDEXAMPLE");
        assert_eq!(credentials.secret_access_key(), "test-secret");
        assert_eq!(credentials.session_token(), Some("test-token"));
    }

    #[test]
    fn aws_default_region_wins_over_aws_region() {
        let config = read(&[
            ("AWS_REGION", "us-west-2"),
            ("AWS_DEFAULT_REGION", "eu-west-1"),
        ]);
        assert_eq!(config.region.as_deref(), Some("eu-west-1"));

        let config = read(&[("AWS_REGION", "us-west-2")]);
        assert_eq!(config.region.as_deref(), Some("us-west-2"));
    }

    #[laravel::test]
    async fn without_both_keys_the_default_credential_chain_signs() {
        let config = read(&[
            ("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE"),
            ("AWS_DEFAULT_REGION", "eu-west-1"),
        ]);
        assert!(config.credentials.is_none());
        assert!(config.endpoint.is_none());

        let sdk = config.load().await;
        let provider = format!("{:?}", sdk.credentials_provider().unwrap());
        assert!(provider.contains("DefaultCredentialsChain"), "{provider}");
    }

    #[test]
    fn the_secret_stays_out_of_debug_output() {
        let config = read(&[
            ("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "test-secret"),
        ]);

        assert!(!format!("{config:?}").contains("test-secret"));
    }
}
