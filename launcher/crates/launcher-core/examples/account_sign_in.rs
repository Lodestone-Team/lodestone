//! Tries the Lodestone account sign-in with a real Minecraft account:
//!
//! ```sh
//! (cd services/connect && npm run dev)   # the service, on this computer
//! cd launcher && cargo run -p launcher-core --example account_sign_in
//! ```
//!
//! It signs in to Microsoft in the browser, gets the player certificate from Mojang,
//! signs in to the service with it, and signs out again. Nothing is saved, and tokens
//! and keys are never printed. `--as-minecraft-launcher` signs in as the official
//! launcher's client instead (the launcher's developer option), with a short code to type
//! at Microsoft's page. `--service URL` uses another service.

use std::time::Duration;

use anyhow::{Context as _, bail};
use futures::{FutureExt as _, executor::block_on};
use launcher_core::{
    account_service::{self, PlayerCertificate},
    auth::{AuthError, Authenticator, ClientIdentity, MsaConfig},
    http,
};
use lodestone_connect::{Service, friend::crypto::PersonKey};

fn main() -> anyhow::Result<()> {
    let mut service = "http://127.0.0.1:8787".to_string();
    let mut as_minecraft_launcher = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--service" => service = args.next().context("--service needs an address")?,
            "--as-minecraft-launcher" => as_minecraft_launcher = true,
            other => bail!("unknown option {other}"),
        }
    }
    let service = Service::from_setting(&service)?;
    block_on(run(&service, as_minecraft_launcher))
}

async fn run(service: &Service, as_minecraft_launcher: bool) -> anyhow::Result<()> {
    let client = http::default_client()?;
    let health = http::get(&format!("{}/v1/health", service.base_url()), None)?;
    if !http::send(&*client, health)
        .await
        .is_ok_and(|answer| answer.is_success())
    {
        bail!(
            "No service at {}. Start it with `npm run dev` in services/connect.",
            service.base_url()
        );
    }

    let auth = Authenticator::new(client.clone(), MsaConfig::from_env());
    let tokens = if as_minecraft_launcher {
        let code = auth
            .start_device_code(ClientIdentity::MinecraftLauncher)
            .await?;
        println!(
            "Open {} and enter this code: {}\n\nWaiting for you to sign in...",
            code.verification_uri, code.user_code
        );
        let sleep = |wait| async move { std::thread::sleep(wait) }.boxed_local();
        auth.complete_device_code(&code, &sleep).await?
    } else {
        let sign_in = auth.start_browser_sign_in(Duration::from_secs(10 * 60))?;
        println!("Open this address and sign in:\n\n{}\n", sign_in.url());
        auth.complete_browser_sign_in(sign_in).await?
    };
    let session = match auth
        .minecraft_session(&tokens.access_token, tokens.identity)
        .await
    {
        Err(AuthError::AppNotApproved) => bail!(
            "Mojang hasn't approved Lodestone's app yet. Try again with --as-minecraft-launcher."
        ),
        session => session?,
    };
    println!("Minecraft: signed in as {}", session.profile.name);

    let endpoints = &auth.config().endpoints;
    let certificate = PlayerCertificate::fetch(&*client, endpoints, &session.access_token).await?;
    println!("Mojang: gave a player certificate");

    // A key for this run only: the real one, in the Keychain, isn't touched.
    let device = PersonKey::generate()?;
    let player = session.profile.id;
    let signed_in =
        account_service::sign_in(&*client, service, player, &certificate, &device).await?;
    let account = account_service::me(&*client, service, &signed_in.token).await?;
    if account != player {
        bail!("the service signed in {account}, not {player}");
    }
    println!("Lodestone: signed in as {account}");
    account_service::sign_out(&*client, service, &signed_in.token).await?;
    println!("Lodestone: signed out. The sign-in works.");
    Ok(())
}
