//! The services this crate packages. Each one, behind the Cargo feature of its name, is a
//! re-export of its `aws-sdk-*` crate, such as `laravel_aws::s3::types::Bucket`, a method of
//! [`Aws`], such as `aws.s3()`, and a helper, such as `laravel_aws::s3().await?`.

use crate::Aws;

macro_rules! services {
    ($($(#[$cfg:meta])? $name:ident $sdk:ident $title:literal,)*) => {
        $(
            $(#[$cfg])?
            #[doc = concat!("The `", stringify!($sdk), "` crate, for ", $title, "'s `Client`, `types` and the rest.")]
            pub use $sdk as $name;
        )*

        impl Aws {
            $(
                $(#[$cfg])?
                #[doc = concat!("The application's ", $title, " client, built from the shared config the first time it's asked for.")]
                pub fn $name(&self) -> $sdk::Client {
                    self.client($sdk::Client::new)
                }
            )*
        }

        $(
            $(#[$cfg])?
            #[doc = concat!("The application's ", $title, " client, as [`Aws::", stringify!($name), "`] returns it.")]
            ///
            /// # Errors
            ///
            /// Fails when [`AwsServiceProvider`](crate::AwsServiceProvider) isn't registered.
            ///
            /// # Panics
            ///
            /// Panics outside the application, as [`laravel::resolve`] does.
            pub async fn $name() -> laravel::Result<$sdk::Client> {
                Ok(laravel::resolve::<Aws>().await?.$name())
            }
        )*

        #[cfg(test)]
        #[laravel::test]
        async fn each_service_builds_its_client() {
            let config = crate::AwsConfig {
                region: Some("eu-west-1".to_owned()),
                ..crate::AwsConfig::default()
            };
            let aws = Aws::new(config.load().await);

            $(
                $(#[$cfg])?
                aws.$name();
            )*
        }
    };
}

services! {
    #[cfg(feature = "bedrockruntime")] bedrockruntime aws_sdk_bedrockruntime "Amazon Bedrock Runtime",
    #[cfg(feature = "cloudfront")] cloudfront aws_sdk_cloudfront "Amazon CloudFront",
    #[cfg(feature = "cloudwatch")] cloudwatch aws_sdk_cloudwatch "Amazon CloudWatch",
    #[cfg(feature = "cloudwatchlogs")] cloudwatchlogs aws_sdk_cloudwatchlogs "Amazon CloudWatch Logs",
    #[cfg(feature = "dynamodb")] dynamodb aws_sdk_dynamodb "Amazon DynamoDB",
    #[cfg(feature = "eventbridge")] eventbridge aws_sdk_eventbridge "Amazon EventBridge",
    #[cfg(feature = "kms")] kms aws_sdk_kms "AWS KMS",
    #[cfg(feature = "lambda")] lambda aws_sdk_lambda "AWS Lambda",
    #[cfg(feature = "s3")] s3 aws_sdk_s3 "Amazon S3",
    #[cfg(feature = "secretsmanager")] secretsmanager aws_sdk_secretsmanager "AWS Secrets Manager",
    #[cfg(feature = "sesv2")] sesv2 aws_sdk_sesv2 "Amazon SES",
    #[cfg(feature = "sns")] sns aws_sdk_sns "Amazon SNS",
    #[cfg(feature = "sqs")] sqs aws_sdk_sqs "Amazon SQS",
    #[cfg(feature = "ssm")] ssm aws_sdk_ssm "AWS Systems Manager",
    // No feature: aws-config depends on STS whatever this crate does.
    sts aws_sdk_sts "AWS STS",
}
