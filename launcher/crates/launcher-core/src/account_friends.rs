//! A Lodestone account's friends (`services/connect`, README.md "Friends and live
//! updates"): the lists, changing them, and the connection that hears each change as it
//! happens ([`Live`]).
//!
//! The service knows players by UUID only. Names are Mojang's: [`find_player`] turns a
//! name someone typed into a UUID, and [`player_name`] a UUID into the name to show.

use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use http_client::{HttpClient, Method};
/// This computer's key for an account.
pub use lodestone_connect::friend::crypto::PersonKey as DeviceKey;
use lodestone_connect::{Error as ServiceError, Service};
use rand::Rng as _;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    Secret, SecretStore,
    account_service::{AccountError, AccountSession, answer, network, request},
    auth::Endpoints,
    friend_list::{hex, secret_name},
    http,
    paths::DataDir,
};

/// A friend, and whether their launcher is open.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OnlineFriend {
    pub uuid: Uuid,
    pub online: bool,
}

/// Someone who asked to be friends, or was asked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FriendRequest {
    pub uuid: Uuid,
}

/// Everything the service keeps about a person's friends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct FriendLists {
    pub friends: Vec<OnlineFriend>,
    /// Requests waiting for this person's answer.
    pub received: Vec<FriendRequest>,
    /// Requests this person made.
    pub sent: Vec<FriendRequest>,
    pub blocked: Vec<Uuid>,
}

impl FriendLists {
    /// Everyone on any of the lists.
    pub fn players(&self) -> impl Iterator<Item = Uuid> + '_ {
        let requests = self.received.iter().chain(&self.sent).map(|r| r.uuid);
        let friends = self.friends.iter().map(|f| f.uuid);
        friends.chain(requests).chain(self.blocked.iter().copied())
    }

    pub fn set_online(&mut self, uuid: Uuid, online: bool) {
        for friend in self.friends.iter_mut().filter(|f| f.uuid == uuid) {
            friend.online = online;
        }
    }
}

/// A change to the lists, always about one other player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Asks to be friends, or accepts if they already asked.
    Request,
    Accept,
    /// Removes a friend, declines a request, or takes one back.
    Remove,
    Block,
    Unblock,
}

/// Makes `change` about `player`. The answer is the lists after it.
pub async fn change(
    client: &dyn HttpClient,
    service: &Service,
    token: &Secret,
    change: Change,
    player: Uuid,
) -> Result<FriendLists, AccountError> {
    let player = player.simple();
    let (method, path) = match change {
        Change::Request => (Method::PUT, format!("friends/{player}")),
        Change::Accept => (Method::POST, format!("friends/{player}/accept")),
        Change::Remove => (Method::DELETE, format!("friends/{player}")),
        Change::Block => (Method::PUT, format!("blocked/{player}")),
        Change::Unblock => (Method::DELETE, format!("blocked/{player}")),
    };
    let url = format!("{}/v3/{path}", service.base_url());
    let request = http::without_body(method, &url, token).map_err(request)?;
    answer(&http::send(client, request).await.map_err(network)?)
}

/// Passes `message` to a friend's open launchers. False when none is open.
pub async fn tell(
    client: &dyn HttpClient,
    service: &Service,
    token: &Secret,
    friend: Uuid,
    message: &str,
) -> Result<bool, AccountError> {
    #[derive(Deserialize)]
    struct Told {
        delivered: bool,
    }
    let url = format!(
        "{}/v3/friends/{}/message",
        service.base_url(),
        friend.simple()
    );
    let body = serde_json::to_vec(&serde_json::json!({ "message": message }))
        .map_err(|err| AccountError::Network(err.to_string()))?;
    let post =
        http::with_body(Method::POST, &url, token, "application/json", body).map_err(request)?;
    let told: Told = answer(&http::send(client, post).await.map_err(network)?)?;
    Ok(told.delivered)
}

/// A Minecraft player, as Mojang names them now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Player {
    #[serde(rename = "id")]
    pub uuid: Uuid,
    pub name: String,
}

/// Whether `name` can be a Minecraft name, so nothing else is put in Mojang's URL.
pub fn is_player_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The player called `name` now; `None` if there's none.
pub async fn find_player(
    client: &dyn HttpClient,
    endpoints: &Endpoints,
    name: &str,
) -> Result<Option<Player>, AccountError> {
    if !is_player_name(name) {
        return Ok(None);
    }
    look_up(client, endpoints, &format!("name/{name}")).await
}

/// The name `uuid` has now; `None` if there's no such player.
pub async fn player_name(
    client: &dyn HttpClient,
    endpoints: &Endpoints,
    uuid: Uuid,
) -> Result<Option<String>, AccountError> {
    let player = look_up(client, endpoints, &uuid.simple().to_string()).await?;
    Ok(player.map(|p| p.name).filter(|name| is_player_name(name)))
}

async fn look_up(
    client: &dyn HttpClient,
    endpoints: &Endpoints,
    what: &str,
) -> Result<Option<Player>, AccountError> {
    let path = format!("minecraft/profile/lookup/{what}");
    let get = http::get(&http::join(&endpoints.minecraft, &path), None).map_err(request)?;
    let response = http::send(client, get).await.map_err(network)?;
    match response.status {
        404 | 204 => Ok(None),
        _ if response.is_success() => response
            .json()
            .map(Some)
            .map_err(|_| AccountError::Unexpected(response.status)),
        status => Err(AccountError::Unexpected(status)),
    }
}

// ---------------------------------------------------------------------------
// This computer's session, in the Keychain

const SESSION_SECRET: &str = "lodestone-launcher/account";

/// What the Keychain keeps for one signed-in account: this computer's key for it, and
/// the session's token.
#[derive(Serialize, Deserialize)]
struct Stored {
    device: String,
    token: String,
}

fn session_name(data: &DataDir, account: Uuid) -> String {
    secret_name(&format!("{SESSION_SECRET}/{}", account.simple()), data)
}

/// The saved session of `account`'s Lodestone account on this computer.
pub async fn read_session(
    data: &DataDir,
    store: &dyn SecretStore,
    account: Uuid,
) -> anyhow::Result<Option<Secret>> {
    let stored = store.read(&session_name(data, account)).await?;
    // one that can't be read is as good as none: signing in again replaces it
    Ok(stored
        .and_then(|stored| serde_json::from_str::<Stored>(stored.expose()).ok())
        .map(|stored| Secret::new(stored.token)))
}

pub async fn save_session(
    data: &DataDir,
    store: &dyn SecretStore,
    session: &AccountSession,
    device: &DeviceKey,
) -> anyhow::Result<()> {
    let stored = serde_json::to_string(&Stored {
        device: hex(device.pkcs8()),
        token: session.token.expose().to_string(),
    })?;
    store
        .write(&session_name(data, session.account), &Secret::new(stored))
        .await
}

/// This computer's key for `account`, from its last sign-in, so signing in again
/// replaces that session. A new one if there was none.
pub async fn device_key(
    data: &DataDir,
    store: &dyn SecretStore,
    account: Uuid,
) -> anyhow::Result<DeviceKey> {
    let stored = store.read(&session_name(data, account)).await?;
    let saved = stored
        .and_then(|stored| serde_json::from_str::<Stored>(stored.expose()).ok())
        .and_then(|stored| crate::friend_list::lodestone_unhex(&stored.device))
        .and_then(|pkcs8| DeviceKey::from_pkcs8(&pkcs8).ok());
    match saved {
        Some(key) => Ok(key),
        None => Ok(DeviceKey::generate()?),
    }
}

pub async fn forget_session(
    data: &DataDir,
    store: &dyn SecretStore,
    account: Uuid,
) -> anyhow::Result<()> {
    store.delete(&session_name(data, account)).await
}

// ---------------------------------------------------------------------------
// Live updates

/// What [`Live`] hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveEvent {
    /// The whole lists: when the connection opens, and after each change.
    Lists(FriendLists),
    Presence {
        uuid: Uuid,
        online: bool,
    },
    /// A friend's launcher says something to this one ([`crate::account_pairing`]).
    Message {
        from: Uuid,
        message: String,
    },
    /// The connection was lost or couldn't be made; it's tried again by itself.
    Lost(String),
    /// The session ended, and so did this: sign in again.
    SignedOut,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Message {
    Friends(FriendLists),
    Presence {
        uuid: Uuid,
        online: bool,
    },
    #[serde(rename = "message")]
    Told {
        from: Uuid,
        message: String,
    },
    /// Something a newer service says.
    #[serde(other)]
    Other,
}

/// The wait before the first new try, doubled after each failure up to the longest.
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_LONGEST: Duration = Duration::from_secs(120);
/// A connection that lasted this long was a good one: the waits start over.
const GOOD_AFTER: Duration = Duration::from_secs(60);

/// How long to wait before try number `failures` + 1: somewhere in the upper half, so
/// launchers cut off at the same moment don't all come back at the same moment.
fn retry_after(failures: u32) -> Duration {
    let wait = RETRY_LONGEST.min(RETRY_FIRST * 2u32.saturating_pow(failures.min(10)));
    wait.mul_f64(rand::rng().random_range(0.5..=1.0))
}

/// A connection to the service that's kept open, on a thread of its own with a small
/// Tokio runtime. Dropping it closes the connection, and friends see this person go
/// offline.
pub struct Live {
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Live {
    pub fn start(
        service: Service,
        token: Secret,
    ) -> std::io::Result<(Self, UnboundedReceiver<LiveEvent>)> {
        let (events, receiver) = unbounded();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        std::thread::Builder::new()
            .name("lodestone-account".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(err) => {
                        let _ = events.unbounded_send(LiveEvent::Lost(err.to_string()));
                        return;
                    }
                };
                runtime.block_on(async move {
                    tokio::select! {
                        // an error: the `Live` was dropped
                        _ = stopped => {}
                        _ = stay_connected(&service, &token, &events) => {}
                    }
                });
            })?;
        Ok((Self { _stop: stop }, receiver))
    }
}

/// Connects, again and again, until the session ends or nobody listens.
async fn stay_connected(service: &Service, token: &Secret, events: &UnboundedSender<LiveEvent>) {
    let mut failures = 0;
    loop {
        let began = Instant::now();
        let event = match listen(service, token, events).await {
            Ok(()) => LiveEvent::SignedOut,
            Err(ServiceError::Service { code, .. }) if code == "signed_out" => LiveEvent::SignedOut,
            Err(err) => LiveEvent::Lost(err.to_string()),
        };
        let over = event == LiveEvent::SignedOut;
        if events.unbounded_send(event).is_err() || over {
            return;
        }
        if began.elapsed() >= GOOD_AFTER {
            failures = 0;
        }
        tokio::time::sleep(retry_after(failures)).await;
        failures += 1;
    }
}

/// One connection, until it's lost (an error) or the session ends.
async fn listen(
    service: &Service,
    token: &Secret,
    events: &UnboundedSender<LiveEvent>,
) -> Result<(), ServiceError> {
    let mut live = service
        .account_live(token.expose())
        .await?
        .ok_or_else(|| ServiceError::Unreachable("this service has no accounts".into()))?;
    while let Some(message) = live.next().await? {
        let event = match serde_json::from_value(message) {
            Ok(Message::Friends(lists)) => LiveEvent::Lists(lists),
            Ok(Message::Presence { uuid, online }) => LiveEvent::Presence { uuid, online },
            Ok(Message::Told { from, message }) => LiveEvent::Message { from, message },
            Ok(Message::Other) => continue,
            Err(err) => {
                log::warn!("a garbled message from the account service: {err}");
                continue;
            }
        };
        if events.unbounded_send(event).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use futures::{StreamExt as _, executor::block_on};

    use super::*;
    use crate::MemorySecretStore;

    #[test]
    fn reads_the_services_messages() {
        let ana = "069a79f444e94726a5befca90e38aaf5";
        let message = format!(
            r#"{{"type":"friends","friends":[{{"uuid":"{ana}","since":1,"online":false}}],
            "received":[],"sent":[{{"uuid":"{ana}","since":2}}],"blocked":["{ana}"]}}"#
        );
        let Ok(Message::Friends(mut lists)) = serde_json::from_str(&message) else {
            panic!("not the lists");
        };
        let ana = Uuid::parse_str(ana).unwrap();
        assert_eq!(lists.players().collect::<Vec<_>>(), [ana; 3]);
        lists.set_online(ana, true);
        assert!(lists.friends[0].online);
        assert!(matches!(
            serde_json::from_str(r#"{"type":"something_new","x":1}"#),
            Ok(Message::Other)
        ));
    }

    #[test]
    fn only_minecraft_names_are_looked_up() {
        for name in ["jeb_", "a", "Sixteen_Letters_"] {
            assert!(is_player_name(name), "{name}");
        }
        for name in ["", "../x", "a b", "é", "Seventeen_Letters"] {
            assert!(!is_player_name(name), "{name}");
        }
    }

    #[test]
    fn waits_grow_and_stay_bounded() {
        for (failures, most) in [(0, 2), (1, 4), (3, 16), (6, 120), (u32::MAX, 120)] {
            let wait = retry_after(failures);
            let most = Duration::from_secs(most);
            assert!(wait <= most && wait >= most / 2, "{failures}: {wait:?}");
        }
    }

    #[test]
    fn a_session_is_saved_with_this_computers_key() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path());
        let store = MemorySecretStore::new();
        let session = AccountSession {
            account: Uuid::from_u128(7),
            token: Secret::new("token"),
        };
        block_on(async {
            let device = device_key(&data, &store, session.account).await.unwrap();
            save_session(&data, &store, &session, &device)
                .await
                .unwrap();
            let read = read_session(&data, &store, session.account).await.unwrap();
            assert_eq!(read.unwrap().expose(), "token");
            let again = device_key(&data, &store, session.account).await.unwrap();
            assert_eq!(again.public(), device.public());
            forget_session(&data, &store, session.account)
                .await
                .unwrap();
            assert!(store.keys().is_empty());
        });
    }

    /// Against a local Worker: see `account_service`'s `signs_in_to_a_local_worker`.
    #[test]
    fn hears_changes_from_a_local_worker() {
        let Some((service, session)) = crate::account_service::tests::local_session() else {
            return;
        };
        let client = http::default_client().unwrap();
        let (live, mut events) = Live::start(service.clone(), session.token.clone()).unwrap();
        block_on(async {
            assert_eq!(
                events.next().await,
                Some(LiveEvent::Lists(FriendLists::default()))
            );
            let other = Uuid::from_u128(9);
            let blocked = change(&*client, &service, &session.token, Change::Block, other)
                .await
                .unwrap();
            assert_eq!(blocked.blocked, [other]);
            assert_eq!(events.next().await, Some(LiveEvent::Lists(blocked)));
            change(&*client, &service, &session.token, Change::Unblock, other)
                .await
                .unwrap();
            events.next().await.unwrap();
            crate::account_service::sign_out(&*client, &service, &session.token)
                .await
                .unwrap();
            assert_eq!(events.next().await, Some(LiveEvent::SignedOut));
            assert_eq!(events.next().await, None);
        });
        drop(live);
    }
}
