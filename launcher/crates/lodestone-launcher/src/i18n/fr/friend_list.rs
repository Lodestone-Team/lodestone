use crate::i18n::{FriendListMsg as M, FriendListPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::AddFriend => "Ajouter un ami",
        M::YourSafetyCode => "Votre code de sécurité",
        M::OpenFailed => "Impossible d’ouvrir votre liste d’amis",
        M::ActionFailed => "Impossible de mettre à jour votre liste d’amis",
        M::NoFriendsYet => "Pas encore d’amis",
        M::RefreshProblem => "Certains amis n’ont pas pu être vérifiés",
        M::CancelLink => "Annuler le lien",
        M::ReplyFrom => "A répondu à votre lien d’ami",
        M::FriendLink => "Lien d’ami",
        M::LinkExpires => "En attente de réponse jusqu’à\u{a0}: {time}",
        M::SaysPlaysAs => "Dit jouer sous le nom {name}",
        M::SameName => "Même nom que {names}. Assurez-vous de savoir qui c’est.",
        M::SafetyCodeIs => "Code de sécurité {code}",
        M::RetireHint => "Retire tous vos amis et repart de zéro, si votre clé a été volée.",
        M::Accept => "Accepter",
        M::Ignore => "Ignorer",
        M::WaitingToConfirm => "En attente de confirmation",
        M::Verified => "Codes identiques",
        M::Hidden => "Masqué pour cet ami",
        M::Retired => "N’utilise plus cette liste d’amis",
        M::TheirName => "Son nom",
        M::NotSharingNow => "Rien de partagé pour le moment",
        M::Servers => "Serveurs",
        M::CompareCodes => "Comparer les codes",
        M::HideFromThem => "Me masquer",
        M::StopHiding => "Ne plus me masquer",
        M::LoadingServers => "Demande des serveurs…",
        M::NoServersShared => "Rien sur cet ordinateur n’est partagé avec vous.",
        M::ServersFailed => "Impossible de lister les serveurs\u{a0}: {error}",
        M::ShowServers => "Afficher les serveurs",
        M::AddTitle => "Ajouter un ami",
        M::SendLinkTitle => "Envoyez-lui un lien d’ami",
        M::SendLinkBody => "Votre ami l’ouvre, puis vous l’acceptez ici.",
        M::MakeLink => "Créer un lien",
        M::LinkWorksOnce => {
            "Utilisable une fois, pendant 24\u{a0}heures. Ne l’envoyez qu’à cette personne."
        }
        M::OpenLinkTitle => "Ou ouvrez son lien d’ami",
        M::LinkPlaceholder => "Lien d’ami (https://connect.lodestone.cc/f/…)",
        M::LookUp => "Consulter",
        M::NotAFriendLink => {
            "Ce n’est pas un lien d’ami. Les liens d’ami commencent par https://connect.lodestone.cc/f/."
        }
        M::PasteFirst => "Collez d’abord un lien d’ami.",
        M::OtherService => {
            "Ce lien est destiné à {host}, qui n’est pas le service Lodestone Connect qu’utilise ce lanceur\u{202F}: il ne peut pas être ouvert ici."
        }
        M::PreviewFrom => "Lien d’ami de",
        M::PreviewCompare => {
            "N’ajoutez que des personnes que vous connaissez. Une fois amis, comparez vos codes de sécurité pour être sûr que c’est bien elles."
        }
        M::AlreadyFriends => "Déjà amis",
        M::Added => "Rien n’est partagé tant que cette personne n’a pas confirmé.",
        M::NeedNameFirst => {
            "Choisissez d’abord votre nom\u{a0}: votre ami le verra avec votre réponse."
        }
        M::NameTitle => "Votre nom",
        M::NameBody => {
            "Vos amis voient ce nom. Si vous le changez, ils verront le nouveau la prochaine fois que leur lanceur vérifiera."
        }
        M::NamePlaceholder => "Votre nom",
        M::NameEmpty => "Choisissez un nom que verront vos amis.",
        M::UseMinecraftName => "Utiliser mon nom Minecraft",
        M::VerifyTitle => "Comparer les codes de sécurité",
        M::VerifyBody => {
            "Appelez cette personne ou retrouvez-la, et lisez-vous vos codes. S’ils sont identiques, personne ne s’est interposé quand vous êtes devenus amis. Ne les comparez pas dans la discussion par laquelle le lien est passé."
        }
        M::YourCode => "Votre code",
        M::TheirCode => "Son code",
        M::CodesMatch => "Les codes sont identiques",
        M::RenameTitle => "Renommer l’ami",
        M::RenameBody => "Vous seul voyez ce nom.",
        M::NicknamePlaceholder => "Surnom",
        M::UseTheirName => "Utiliser son nom",
        M::Retire => "Retirer l’identité",
        M::RetireTitle => "Retirer votre identité d’ami\u{202F}?",
        M::RetireBody => {
            "Chacun de vos amis est prévenu que cette identité est retirée\u{202F}: ils vous retirent et cessent de faire confiance aux mods de vos serveurs. Ensuite, votre clé, votre liste d’amis et vos liens d’ami en cours sont supprimés de cet ordinateur. Faites-le si votre clé a pu être volée, ou pour repartir de zéro."
        }
        M::RetireWarning => {
            "C’est irréversible. Pour redevenir ami avec quelqu’un, vous créez une nouvelle identité et l’ajoutez de nouveau avec de nouveaux liens d’ami."
        }
        M::RetireUnderstood => {
            "J’ai compris\u{a0}: tous mes amis sont retirés, et c’est irréversible"
        }
        M::RetireConfirm => "Retirer l’identité",
        M::SharingFrom => "Partage des serveurs avec vos amis",
        M::RetireCore => "Retirer",
        M::RetireCoreTitle => "Retirer l’hôte\u{202F}?",
        M::RetireCoreBody => {
            "Vos amis sont prévenus d’oublier cet hôte\u{a0}: ils ne voient plus ses serveurs et ne font plus confiance à leurs mods. Faites-le pour un ordinateur perdu ou volé, ou depuis lequel vous ne partagez plus."
        }
        M::RetireCoreWarning => {
            "C’est irréversible. Cet hôte n’est plus jamais montré à vos amis, même s’il se synchronise. Pour partager de nouveau depuis cet ordinateur, il lui faut un nouveau certificat d’ami : Lodestone Host sur cet ordinateur en propose un dans les Paramètres d’un serveur, sous Amis."
        }
        M::RetireCoreConfirm => "Retirer l’hôte",
        M::RemoveTitle => "Retirer l’ami\u{202F}?",
        M::RemoveBody => {
            "Vous ne voyez plus vos serveurs respectifs. Les liens d’invitation que vous lui avez envoyés fonctionnent jusqu’à ce que vous en créiez de nouveaux dans Lodestone Host."
        }
        M::RemoveFriend => "Retirer cet ami",
        M::ShareLan => "Partager les mondes LAN avec mes amis",
        M::ShareLanBody => "Vos amis peuvent rejoindre le monde tant qu’il est ouvert.",
        M::LanNoneOpen => "Dans le jeu, ouvrez un monde et choisissez Ouvrir au LAN.",
        M::LanSharing => "Partagé avec vos amis",
        M::LanStarting => "Préparation du partage…",
        M::LanProblem => "Impossible de partager vos mondes LAN\u{a0}: {error}",
        M::LanNoList => {
            "Ajoutez d’abord un ami\u{a0}: seules les personnes de votre liste d’amis voient vos mondes LAN."
        }
        M::LanOnlineMode => "Vos amis ont besoin d’un compte Microsoft pour rejoindre.",
        M::LanFromHere => "Mondes LAN de ce launcher",
        M::LanWorlds => "Mondes LAN",
        M::LanWorld => "Monde LAN",
        M::OpenNow => "ouvert maintenant",
        M::LanOpenStatus => "Monde LAN ouvert",
        M::LanNeedsMicrosoft => {
            "Nécessite un compte Microsoft\u{a0}: le monde est en mode en ligne."
        }
        M::LanModded => "Il vous faut les mêmes mods pour le rejoindre.",
    }
}

pub fn plural(message: P) -> [&'static str; 2] {
    match message {
        P::AnsweredTimes => [
            "Ce lien a reçu {count} réponse. Quelqu’un d’autre a peut-être ce lien\u{a0}: comparez les codes de sécurité avant d’accepter.",
            "Ce lien a reçu {count} réponses. Quelqu’un d’autre a peut-être ce lien\u{a0}: comparez les codes de sécurité avant d’accepter.",
        ],
    }
}
