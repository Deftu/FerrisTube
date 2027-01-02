use ferristube_account::Identity;
use ferristube_innertube::{BellChoice, BellLevel, EditFailure, SubscribeAction, Unsubscribe, YouTube};
use ferristube_text::account;

#[derive(Clone, Copy, Debug, Default)]
pub struct Subscribed {
    pub is_subscribed: bool,
    pub level: Option<BellLevel>,
}

#[derive(Clone)]
pub enum SubscriptionChange {
    Subscribe,
    Unsubscribe(Option<Unsubscribe>),
    Bell(BellChoice),
}

impl SubscriptionChange {
    // What it leads to.
    pub fn apply(&self, known: &mut Subscribed) {
        match self {
            // What every new subscription starts with.
            Self::Subscribe => *known = Subscribed { is_subscribed: true, level: Some(BellLevel::Personalized) },
            Self::Unsubscribe(_) => known.is_subscribed = false,
            Self::Bell(choice) => known.level = Some(choice.level),
        }
    }

    pub async fn send(&self, youtube: &YouTube, who: &Identity, channel: &str) -> Result<(), EditFailure> {
        match self {
            Self::Subscribe => youtube.change_subscription(who, channel, SubscribeAction::Subscribe).await,
            Self::Unsubscribe(sent) => youtube.unsubscribe(who, channel, sent.as_ref()).await,
            Self::Bell(choice) => youtube.set_bell(who, choice).await,
        }
    }

    pub fn notice(&self, failure: &EditFailure) -> &'static str {
        let text = match (self, failure) {
            (Self::Bell(_), EditFailure::Refused(_)) => account::BELL_NOT_CHANGED,
            (Self::Bell(_), EditFailure::Unclear(_)) => account::BELL_UNCLEAR,
            (_, EditFailure::Refused(_)) => account::SUBSCRIPTION_NOT_CHANGED,
            (_, EditFailure::Unclear(_)) => account::SUBSCRIPTION_UNCLEAR,
        };
        text.get()
    }
}
