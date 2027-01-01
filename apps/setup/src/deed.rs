use crate::words::Words;

// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Install,
    Update,
    Repair,
    AskToRemove,
    Remove,
    AskToDelete,
    Delete,
    ShowFolder,
    RemoveRule,
    Cancel,
    Close,
    OpenApp,
    ShowLog,
    TryAgain,
    Download,
}

impl Deed {
    pub fn id(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Repair => "repair",
            Self::AskToRemove => "ask-to-remove",
            Self::Remove => "remove",
            Self::AskToDelete => "ask-to-delete",
            Self::Delete => "delete",
            Self::ShowFolder => "show-folder",
            Self::RemoveRule => "remove-rule",
            Self::Cancel => "cancel",
            Self::Close => "close",
            Self::OpenApp => "open-app",
            Self::ShowLog => "show-log",
            Self::TryAgain => "try-again",
            Self::Download => "download",
        }
    }

    pub fn label(self, words: &Words) -> &'static str {
        match self {
            Self::Install => words.install_button,
            Self::Update => words.update_button,
            Self::Repair => words.repair_button,
            Self::AskToRemove | Self::Remove => words.remove_button,
            Self::AskToDelete => words.delete_now_button,
            Self::Delete => words.delete_button,
            Self::ShowFolder => words.folder_button,
            Self::RemoveRule => words.rule_button,
            Self::Cancel => words.cancel_button,
            Self::Close => words.close_button,
            Self::OpenApp => words.open_button,
            Self::ShowLog => words.log_button,
            Self::TryAgain => words.again_button,
            Self::Download => words.download_button,
        }
    }
}
