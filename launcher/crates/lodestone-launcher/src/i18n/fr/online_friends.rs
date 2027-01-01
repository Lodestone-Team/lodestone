use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "Amis par nom Minecraft",
        M::OffBody => {
            "Ajoutez des amis par leur nom Minecraft. Ils voient quand votre launcher est ouvert, et le serveur de Lodestone conserve votre liste d’amis."
        }
        M::TurnOn => "Activer",
        M::NeedsMicrosoft => {
            "Avec un compte Microsoft, vous pouvez ajouter des amis par leur nom Minecraft."
        }
        M::SettingsTitle => "Paramètres des amis",
        M::OnBody => "Vos amis voient quand votre launcher est ouvert.",
        M::Connecting => "Connexion…",
        M::Reconnecting => "Non connecté. Nouvelle tentative…",
        M::Failed => "Connexion impossible\u{a0}: {error}",
        M::NamePlaceholder => "Nom Minecraft ou lien d’ami",
        M::NoSuchPlayer => "Aucun joueur Minecraft ne s’appelle {name}.",
        M::NewComputer => "A ajouté un nouvel ordinateur. Si cela vous étonne, demandez-lui.",
        M::RequestTo => "Envoyer une demande à {name}",
        M::NoAccount => {
            "{name} n’a pas activé les amis par nom Minecraft. Envoyez-lui un lien d’ami."
        }
        M::Yourself => "C’est vous.",
        M::YouBlocked => {
            "Vous avez bloqué {name}. Débloquez d’abord ce joueur dans les paramètres des amis."
        }
        M::ActionFailed => "Cela n’a pas fonctionné\u{a0}: {error}",
        M::WantsToBeFriends => "Veut être votre ami",
        M::InviteNoAccount => {
            "{name} n’a pas activé les amis par nom Minecraft. Vous restez amis par lien."
        }
        M::Accept => "Accepter",
        M::Decline => "Refuser",
        M::Block => "Bloquer",
        M::Unblock => "Débloquer",
        M::Blocked => "Bloqué",
        M::Waiting => "Demande envoyée",
        M::CancelRequest => "Annuler la demande",
        M::Online => "En ligne",
        M::Offline => "Hors ligne",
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
    match message {}
}
