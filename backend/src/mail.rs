//! Pengiriman email OTP lewat SMTP, mengikuti konfigurasi `MAIL_*` Laravel.

use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::Config;
use crate::error::AppError;

fn is_ssl(config: &Config) -> bool {
    let encryption = config.mail_encryption.to_lowercase();
    config.mail_port == 465
        || encryption == "ssl"
        || encryption == "smtps"
        || config.mail_scheme.to_lowercase() == "smtps"
}

pub async fn send_otp(config: &Config, to: &str, otp: &str) -> Result<(), AppError> {
    let mailer = config.mail_mailer.to_lowercase();
    if mailer == "log" || mailer.is_empty() || config.mail_host.trim().is_empty() {
        tracing::info!(email = %to, "OTP reset kata sandi (mailer log): {}", otp);
        return Ok(());
    }

    let from_address = if config.mail_from_address.trim().is_empty() {
        "no-reply@darkotech.id".to_string()
    } else {
        config.mail_from_address.clone()
    };
    let from = Mailbox::new(
        Some(config.mail_from_name.clone()),
        from_address
            .parse()
            .map_err(|err| AppError::internal(format!("alamat pengirim tidak valid: {err}")))?,
    );
    let to_mailbox = to
        .parse::<Mailbox>()
        .map_err(|err| AppError::BadRequest(format!("Alamat email tidak valid: {err}")))?;

    let body = format!(
        "Halo,\n\nKode OTP reset kata sandi darkotech AI Anda: {otp}\n\n\
         Kode ini berlaku 15 menit. Abaikan email ini bila Anda tidak memintanya.\n"
    );
    let email = Message::builder()
        .from(from)
        .to(to_mailbox)
        .subject("Reset Password OTP - darkotech AI")
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|err| AppError::internal(format!("email gagal disusun: {err}")))?;

    let host = config.mail_host.trim().to_string();
    let mut builder = if is_ssl(config) {
        let tls = lettre::transport::smtp::client::Tls::Wrapper(
            lettre::transport::smtp::client::TlsParameters::new(host.clone())
                .map_err(|err| AppError::internal(format!("TLS SMTP tidak valid: {err}")))?,
        );
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host.clone())
            .port(config.mail_port)
            .tls(tls)
    } else if config.mail_encryption.trim().is_empty() && config.mail_scheme.trim().is_empty() {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host.clone())
            .port(config.mail_port)
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|err| AppError::internal(format!("SMTP gagal disiapkan: {err}")))?
            .port(config.mail_port)
    };

    if !config.mail_username.trim().is_empty() {
        builder = builder.credentials(Credentials::new(
            config.mail_username.clone(),
            config.mail_password.clone(),
        ));
    }

    let transport = builder.build();
    transport
        .send(email)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "gagal mengirim email OTP");
            AppError::BadRequest(
                "Gagal mengirim email. Pastikan konfigurasi SMTP benar.".into(),
            )
        })?;

    Ok(())
}
