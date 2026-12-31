use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "Amis par nom Minecraft",
        M::Hint => "Ajoutez des joueurs par leur nom et voyez qui est en ligne.",
        M::OffBody => {
            "Lodestone vérifie votre compte Minecraft une fois. Vos amis voient ensuite quand votre launcher est ouvert, et le serveur de Lodestone conserve votre liste d’amis."
        }
        M::TurnOn => "Activer",
        M::NeedsMicrosoft => "Passez à un compte Microsoft pour utiliser ceci.",
        M::Connecting => "Connexion…",
        M::Reconnecting => "Non connecté. Nouvelle tentative…",
        M::Failed => "Connexion impossible\u{a0}: {error}",
        M::NamePlaceholder => "Nom Minecraft",
        M::SendRequest => "Envoyer la demande",
        M::NoSuchPlayer => "Aucun joueur Minecraft ne s’appelle {name}.",
        M::NoAccount => {
            "{name} n’a pas encore activé cette fonction. Demandez-lui de le faire, ou envoyez-lui un lien d’ami."
        }
        M::Yourself => "C’est vous.",
        M::YouBlocked => "Vous avez bloqué {name}. Débloquez d’abord ce joueur.",
        M::ActionFailed => "Cela n’a pas fonctionné\u{a0}: {error}",
        M::WantsToBeFriends => "Veut être votre ami",
        M::OnFriendList => {
            "Déjà votre ami par lien. Son launcher indique qu’il joue sous le nom {name}."
        }
        M::InviteNoAccount => {
            "{name} n’a pas encore activé cette fonction. Vous restez amis par lien."
        }
        M::Accept => "Accepter",
        M::Decline => "Refuser",
        M::Block => "Bloquer",
        M::Unblock => "Débloquer",
        M::Blocked => "Bloqué",
        M::Waiting => "En attente de réponse",
        M::CancelRequest => "Annuler la demande",
        M::Online => "En ligne",
        M::Offline => "Hors ligne",
        M::Remove => "Retirer",
        M::ReallyRemove => "Oui, retirer",
        M::Empty => "Pas encore d’amis ici. Ajoutez quelqu’un par son nom Minecraft.",
        M::UnknownPlayer => "Joueur inconnu",
        M::TurnOff => "Désactiver",
        M::TurnOffBody => {
            "Vos amis vous verront hors ligne. Garder vos amis pour la prochaine fois, ou les supprimer du serveur de Lodestone\u{a0}?"
        }
        M::KeepFriends => "Désactiver, garder les amis",
        M::DeleteFriends => "Supprimer les amis",
    }
}

pub fn plural(message: P) -> [&'static str; 2] {
    match message {
        P::OnlineNow => ["{count} ami en ligne", "{count} amis en ligne"],
    }
}
