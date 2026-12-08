use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{Aws, AwsConfig};

/// Registers [`Aws`], the application's AWS clients, and the `aws:whoami` command.
///
/// Register it in `src/app.rs`:
///
/// ```no_run
/// use laravel::Application;
///
/// let app = Application::configure().with_providers(|providers| {
///     providers.add(laravel_aws::AwsServiceProvider);
/// });
/// # let _ = app;
/// ```
///
/// The shared config is loaded the first time a client is asked for, so an application that
/// never calls AWS never looks for credentials.
#[derive(Debug, Clone, Copy, Default)]
pub struct AwsServiceProvider;

impl ServiceProvider for AwsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));

        app.singleton(|app: Container| async move {
            Ok(Aws::new(app.config().section::<AwsConfig>().load().await))
        });
    }
}
