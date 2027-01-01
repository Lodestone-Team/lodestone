//! Pairing two account friends' launchers, so they can join each other's servers.
//!
//! Joining works through the friend list ([`crate::friend_list`]): two computers that
//! share a secret the service doesn't have. People make that secret with a friend link.
//! Account friends already told the service who they want to be friends with, so their
//! launchers send the link and its answer through it instead
//! ([`crate::account_friends::tell`]), without asking anyone:
//!
//! 1. One launcher makes a friend link and sends it ([`PairMessage::Link`]).
//! 2. The other answers the link and says with which key ([`PairMessage::Answered`]).
//! 3. The first accepts the answer from exactly that key ([`PairMessage::Confirmed`]).
//!
//! The secret comes from a key exchange, so a service that only passes messages on, or
//! someone who reads them later, can't work it out. A service that lies during the
//! exchange could put its own key in between, as whoever delivers a friend link can. The
//! apps trust the service with that for friends added by name, as with who has which
//! account, and ask for safety codes only from friends by link
//! ([`crate::friend_list::Friend::by_link`]).

use serde::{Deserialize, Serialize};

use crate::friend_list::{FriendStatus, Friends, FriendsError, StatePlayer};

/// What one launcher tells the other's. Keys are person keys, 64 hex digits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairMessage {
    /// A friend link to answer.
    Link(String),
    /// The link was answered with this key, or its maker already is a friend of it.
    Answered(String),
    /// This key accepted the answer: ask for its first state.
    Confirmed(String),
}

impl PairMessage {
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("strings serialize")
    }

    /// `None` for anything a newer launcher may say.
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// How answering a friend's link went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// The key of the link's maker.
    pub friend: String,
    /// They weren't friends before.
    pub new: bool,
}

impl Friends {
    /// The link to send: the open one with this code, or a new one. Returns its code too.
    pub async fn pairing_link(
        &mut self,
        code: Option<&str>,
    ) -> Result<(String, String), FriendsError> {
        self.reload()?;
        if let Some(code) = code
            && let Some(link) = self.open_link(code)?
        {
            return Ok((code.to_string(), link));
        }
        let before: Vec<String> = self.book.links.iter().map(|l| l.code.clone()).collect();
        let link = self.create_link().await?;
        let made = self.book.links.iter().find(|l| !before.contains(&l.code));
        let made = made.ok_or(FriendsError::Missing)?;
        Ok((made.code.clone(), link))
    }

    /// Answers a friend's link. Already friends with its maker, there's nothing to do; an
    /// answer they never confirmed (another computer of this person's was quicker) is
    /// replaced.
    pub async fn answer_pairing(&mut self, link: &str) -> Result<Answered, FriendsError> {
        let maker = self.preview_link(link).await?.key;
        let status = self.book.friend(&maker).map(|f| f.status);
        match status {
            Some(FriendStatus::Active) => {
                return Ok(Answered {
                    friend: maker,
                    new: false,
                });
            }
            Some(_) => self.remove(&maker).await?,
            None => {}
        }
        self.answer_link(link).await?;
        Ok(Answered {
            friend: maker,
            new: true,
        })
    }

    /// Accepts `key`'s answer to the link `code`. True when they weren't friends before.
    pub async fn confirm_pairing(
        &mut self,
        code: Option<&str>,
        key: &str,
    ) -> Result<bool, FriendsError> {
        self.reload()?;
        match self.book.friend(key).map(|f| f.status) {
            // the link stays: another computer of theirs may be answering it
            Some(FriendStatus::Active) => return Ok(false),
            // this computer answered a link of theirs that they never confirmed
            Some(_) => self.remove(key).await?,
            None => {}
        }
        self.accept_reply(code.unwrap_or_default(), key).await?;
        Ok(true)
    }

    /// Notes which Minecraft account each of these friends (by key) was added by.
    pub fn set_accounts(&mut self, accounts: &[(String, StatePlayer)]) -> Result<(), FriendsError> {
        self.reload()?;
        self.modify(|book| {
            for friend in &mut book.friends {
                if let Some((_, account)) = accounts.iter().find(|(key, _)| *key == friend.key) {
                    friend.account = Some(account.clone());
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use futures::executor::block_on;
    use lodestone_connect::Service;

    use super::*;
    use crate::{MemorySecretStore, paths::DataDir};

    /// A person's friend list at the service, with a name.
    fn person(dir: &Path, service: &Service, name: &str) -> Friends {
        let store = MemorySecretStore::new();
        let data = DataDir::at(dir);
        let list = Friends::create(&data, &store, service.clone());
        let mut list = block_on(list).unwrap();
        list.set_name(name).unwrap();
        list
    }

    fn status(list: &Friends, of: &Friends) -> Option<FriendStatus> {
        list.book.friend(&of.me().to_hex()).map(|f| f.status)
    }

    /// Against the introduction service at CONNECT_TEST_SERVICE (`npm run dev` in
    /// services/connect). Skipped without it.
    #[test]
    fn launchers_pair_and_a_second_computer_can_too() {
        let Some(url) = std::env::var("CONNECT_TEST_SERVICE").ok() else {
            return;
        };
        let service = Service::parse(&url).unwrap();
        let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
        let mut ana = person(dirs[0].path(), &service, "Ana");
        // Ben's two computers both get Ana's link
        let mut ben = person(dirs[1].path(), &service, "Ben");
        let mut laptop = person(dirs[2].path(), &service, "Ben");
        let key = |list: &Friends| list.me().to_hex();
        block_on(async {
            let (code, link) = ana.pairing_link(None).await.unwrap();
            // sent again, it's the same link
            let again = ana.pairing_link(Some(&code)).await.unwrap();
            assert_eq!(again, (code.clone(), link.clone()));
            for list in [&mut ben, &mut laptop] {
                let answered = list.answer_pairing(&link).await.unwrap();
                assert_eq!((answered.friend, answered.new), (key(&ana), true));
            }
            assert!(ana.confirm_pairing(Some(&code), &key(&ben)).await.unwrap());
            ben.refresh().await.unwrap();
            assert_eq!(status(&ana, &ben), Some(FriendStatus::Active));
            assert_eq!(status(&ben, &ana), Some(FriendStatus::Active));

            // the laptop was too late: it makes a link of its own instead
            let late = ana.confirm_pairing(Some(&code), &key(&laptop)).await;
            assert!(late.is_err());
            assert_eq!(status(&laptop, &ana), Some(FriendStatus::Pending));
            let (code, link) = laptop.pairing_link(None).await.unwrap();
            assert!(ana.answer_pairing(&link).await.unwrap().new);
            // both of Ben's computers hear the answer
            assert!(!ben.confirm_pairing(None, &key(&ana)).await.unwrap());
            let accepted = laptop.confirm_pairing(Some(&code), &key(&ana)).await;
            assert!(accepted.unwrap());
            ana.refresh().await.unwrap();
            assert_eq!(status(&laptop, &ana), Some(FriendStatus::Active));
            assert_eq!(status(&ana, &laptop), Some(FriendStatus::Active));
            let (_, link) = laptop.pairing_link(None).await.unwrap();
            assert!(!ana.answer_pairing(&link).await.unwrap().new);
            assert!(ana.book.links.is_empty());
        });
    }

    #[test]
    fn messages_read_back_and_newer_ones_are_skipped() {
        let message = PairMessage::Link("https://example.com/f/A#b".into());
        assert_eq!(message.to_text(), r#"{"link":"https://example.com/f/A#b"}"#);
        assert_eq!(PairMessage::parse(&message.to_text()), Some(message));
        for other in ["", "{}", r#"{"dance":"now"}"#, r#"{"link":5}"#] {
            assert_eq!(PairMessage::parse(other), None, "{other}");
        }
    }
}
