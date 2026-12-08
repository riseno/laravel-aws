use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::Aws;
use crate::sts::error::DisplayErrorContext;

/// Print the AWS account and ARN that the application's credentials belong to
#[command("aws:whoami")]
pub async fn whoami(console: &mut Console, aws: Inject<Aws>) -> u8 {
    match aws.sts().get_caller_identity().send().await {
        Ok(identity) => {
            console.line(format!(
                "Account: {}",
                identity.account().unwrap_or_default()
            ));
            console.line(format!("ARN: {}", identity.arn().unwrap_or_default()));
            0
        }
        Err(error) => {
            console.error(format!(
                "The AWS credentials couldn't be checked: {}",
                DisplayErrorContext(&error)
            ));
            1
        }
    }
}
