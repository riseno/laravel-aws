use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use aws_config::Region;
use aws_config::identity::IdentityCache;
use aws_config::sts::AssumeRoleProvider;
use aws_credential_types::provider::error::CredentialsError;
use aws_credential_types::provider::{ProvideCredentials, SharedCredentialsProvider, future};

use crate::Aws;
use crate::sts::error::{ProvideErrorMetadata, SdkError};
use crate::sts::operation::assume_role::AssumeRoleError;

/// Everything a role is assumed with. Each distinct one is assumed once, with credentials of its
/// own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Role {
    arn: String,
    external_id: Option<String>,
    session_name: Option<String>,
    duration: Option<Duration>,
    region: Option<String>,
}

/// A role in another AWS account, from [`Aws::assume_role`] or [`assume_role`]. Await it for that
/// account's [`Aws`], whose config and clients sign with the role's credentials:
///
/// ```no_run
/// # async fn example(aws: &laravel_aws::Aws) -> laravel::Result<()> {
/// let customer = aws
///     .assume_role("arn:aws:iam::444455556666:role/reqit")
///     .external_id("7f3c1a9e")
///     .await?;
///
/// let identity = customer.sts().get_caller_identity().send().await?;
/// # Ok(()) }
/// ```
///
/// The role is assumed with STS `AssumeRole` the first time a client calls AWS, and its
/// credentials are refreshed before they expire. Awaiting the same role, external ID, session
/// name, duration and region again returns the same [`Aws`], so the credentials are shared by
/// every request and job, and never by two external IDs.
#[must_use = "await it for the role's `Aws`"]
#[derive(Debug)]
pub struct PendingRole<'a> {
    aws: Option<&'a Aws>,
    role: Role,
}

impl PendingRole<'_> {
    /// The external ID the role's trust policy asks for, in its `sts:ExternalId` condition.
    pub fn external_id(mut self, external_id: impl Into<String>) -> Self {
        self.role.external_id = Some(external_id.into());
        self
    }

    /// The session's name, which the role's account sees in CloudTrail. Without one, aws-config
    /// names it `assume-role-provider-` and the time in milliseconds.
    pub fn session_name(mut self, session_name: impl Into<String>) -> Self {
        self.role.session_name = Some(session_name.into());
        self
    }

    /// How long each set of credentials lasts, from 15 minutes to the role's maximum session
    /// duration. Without one, an hour.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.role.duration = Some(duration);
        self
    }

    /// The region of the role's clients and of the STS endpoint that assumes it. Without one, the
    /// application's.
    pub fn region(mut self, region: impl Into<String>) -> Self {
        self.role.region = Some(region.into());
        self
    }
}

impl<'a> IntoFuture for PendingRole<'a> {
    type Output = laravel::Result<Arc<Aws>>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            match self.aws {
                Some(aws) => Ok(aws.assumed(self.role).await),
                None => Ok(laravel::resolve::<Aws>().await?.assumed(self.role).await),
            }
        })
    }
}

impl Aws {
    /// The role `arn` in another AWS account, which the application assumes with its own
    /// credentials. Set its external ID and the rest on the [`PendingRole`], then await it for that
    /// account's [`Aws`].
    pub fn assume_role(&self, arn: impl Into<String>) -> PendingRole<'_> {
        PendingRole {
            aws: Some(self),
            role: Role {
                arn: arn.into(),
                ..Role::default()
            },
        }
    }

    async fn assumed(&self, mut role: Role) -> Arc<Aws> {
        // The application's region, given or not, is the same role.
        role.region = role.region.or_else(|| {
            self.config()
                .region()
                .map(|region| region.as_ref().to_owned())
        });
        if let Some(aws) = self.roles().get(&role) {
            return aws.clone();
        }

        let mut provider = AssumeRoleProvider::builder(&role.arn).configure(self.config());
        if let Some(external_id) = &role.external_id {
            provider = provider.external_id(external_id);
        }
        if let Some(session_name) = &role.session_name {
            provider = provider.session_name(session_name);
        }
        if let Some(duration) = role.duration {
            provider = provider.session_length(duration);
        }
        if let Some(region) = &role.region {
            provider = provider.region(Region::new(region.clone()));
        }
        let credentials = RoleCredentials {
            arn: role.arn.clone(),
            provider: provider.build().await,
        };
        let config = self
            .config()
            .to_builder()
            .region(role.region.clone().map(Region::new))
            .credentials_provider(SharedCredentialsProvider::new(credentials))
            // A cache of the role's own, since the application's keeps 64 sets of credentials at most.
            .identity_cache(IdentityCache::lazy().build())
            .build();

        // ponytail: every role is kept for the life of the process. Evict idle ones if an
        // application assumes many thousands.
        self.roles()
            .entry(role)
            .or_insert_with(|| Arc::new(Aws::new(config)))
            .clone()
    }

    fn roles(&self) -> MutexGuard<'_, HashMap<Role, Arc<Aws>>> {
        self.roles.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The application's role `arn` in another AWS account, as [`Aws::assume_role`] returns it, for
/// code that has no `Aws` at hand:
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// let customer = laravel_aws::assume_role("arn:aws:iam::444455556666:role/reqit")
///     .external_id("7f3c1a9e")
///     .await?;
/// # Ok(()) }
/// ```
///
/// Awaiting it fails when [`AwsServiceProvider`](crate::AwsServiceProvider) isn't registered, and
/// panics outside the application, as [`laravel::resolve`] does.
pub fn assume_role(arn: impl Into<String>) -> PendingRole<'static> {
    PendingRole {
        aws: None,
        role: Role {
            arn: arn.into(),
            ..Role::default()
        },
    }
}

/// aws-config's credentials for the role, with errors that say what to fix.
#[derive(Debug)]
struct RoleCredentials {
    arn: String,
    provider: AssumeRoleProvider,
}

impl ProvideCredentials for RoleCredentials {
    fn provide_credentials<'a>(&'a self) -> future::ProvideCredentials<'a>
    where
        Self: 'a,
    {
        future::ProvideCredentials::new(async move {
            let credentials = self.provider.provide_credentials().await;

            credentials.map_err(|error| advise(&self.arn, error))
        })
    }
}

/// `error`, behind what to do about it when that's known.
fn advise(arn: &str, error: CredentialsError) -> CredentialsError {
    let chain = || {
        std::iter::successors(Some(&error as &(dyn Error + 'static)), |error| {
            (*error).source()
        })
    };
    let code = chain()
        .find_map(|error| error.downcast_ref::<SdkError<AssumeRoleError>>())
        .and_then(|error| error.as_service_error()?.code());
    let no_credentials = matches!(
        code,
        Some("InvalidClientTokenId" | "SignatureDoesNotMatch" | "ExpiredToken")
    ) || chain().any(|error| {
        matches!(
            error.downcast_ref(),
            Some(CredentialsError::CredentialsNotLoaded(_))
        )
    });

    let advice = if code == Some("AccessDenied") {
        format!(
            "AWS refused to let the application assume the role `{arn}`: check that the role's \
             trust policy allows the application's own identity, which `aws:whoami` prints, to \
             call `sts:AssumeRole`, and that the external ID given to `external_id` matches the \
             policy's `sts:ExternalId` condition"
        )
    } else if no_credentials {
        format!(
            "the application has no working AWS credentials of its own to assume the role \
             `{arn}` with: set `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, or give the \
             application a role, such as an instance or task role, and check what it signs with \
             using `aws:whoami`"
        )
    } else {
        return error;
    };

    CredentialsError::provider_error(Advice {
        advice,
        source: error,
    })
}

#[derive(Debug)]
struct Advice {
    advice: String,
    source: CredentialsError,
}

impl fmt::Display for Advice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.advice)
    }
}

impl Error for Advice {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(test)]
mod tests {
    use aws_credential_types::credential_fn::provide_credentials_fn;

    use super::*;
    use crate::AwsConfig;
    use crate::sts::error::DisplayErrorContext;

    #[laravel::test]
    async fn without_credentials_of_its_own_the_error_says_how_to_give_it_some() {
        let config = AwsConfig {
            region: Some("eu-west-1".to_owned()),
            ..AwsConfig::default()
        };
        let none = provide_credentials_fn(|| async {
            Err(CredentialsError::not_loaded("no credentials in the chain"))
        });
        let config = config
            .load()
            .await
            .into_builder()
            .credentials_provider(SharedCredentialsProvider::new(none))
            .build();
        let role = Aws::new(config)
            .assume_role("arn:aws:iam::444455556666:role/reqit")
            .await
            .unwrap();

        let error = role.sts().get_caller_identity().send().await.unwrap_err();

        let message = DisplayErrorContext(&error).to_string();
        assert!(
            message.contains(
                "no working AWS credentials of its own to assume the role \
                 `arn:aws:iam::444455556666:role/reqit` with: set `AWS_ACCESS_KEY_ID`"
            ),
            "{message}"
        );
    }
}
