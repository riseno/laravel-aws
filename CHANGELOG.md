# Changelog

## 0.4.0

- Supports `laravel-rust` 0.5.0, which it now requires (`=0.5.0`). For `laravel-rust` 0.4, stay on 0.3. No change to the crate's API was forced, and the crate makes no database writes, so the retry of writes after a dropped connection doesn't touch it.

## 0.3.0

- Supports `laravel-rust` 0.4.0, which it now requires. For `laravel-rust` 0.3, stay on 0.2. No change to the crate's API was forced.
- Added the packages.atomesh.io page as the crate's homepage on crates.io.

## 0.2.1

- Rewrote the README, with the reference in docs/api.md; no API changes. The source stays flat, since each kind is one file.

## 0.2.0

- Supports `laravel-rust` 0.3.0, which it now requires. For `laravel-rust` 0.2, stay on 0.1.
- No changes to the crate's API: 0.3.0's breaking changes (the database drivers, CSRF's `403`, fallbacks) don't touch it.

## 0.1.1

- docs.rs documents six of the services, S3, SQS, SES, DynamoDB, SNS and Secrets Manager, with STS: it ran out of memory on 0.1.0 checking all 14 SDK crates at once.

## 0.1.0

- First release: clients for 14 AWS services, one Cargo feature each, built from one shared config and sent through Laravel's HTTP client, and the `aws:whoami` command.
