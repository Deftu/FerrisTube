use serde_json::Value;

use crate::json::{array, find, find_all, image, text};
use crate::rich_text::{RichText, Target, target};

// What a video's page offers and only the website can do. A name is YouTube's own word for it, and missing where
// YouTube doesn't offer it.
#[derive(Clone, Debug, Default)]
pub struct OnWebsite {
    pub clip: Option<String>,
    pub thanks: Option<String>,
    // For a new video of a small channel.
    pub hype: Option<String>,
    pub report: Option<String>,
    // Of the channel's memberships.
    pub join: Option<String>,
    pub shop: Option<Shop>,
}

// What the channel sells.
#[derive(Clone, Debug)]
pub struct Shop {
    // "Shop the 3Blue1Brown store"
    pub title: String,
    // "From Dftba Records"
    pub vendor: Option<String>,
    pub url: Option<String>,
    pub about: Option<ShopNotice>,
    pub products: Vec<Product>,
}

// Who earns money with it.
#[derive(Clone, Debug)]
pub struct ShopNotice {
    pub label: String,
    pub text: RichText,
}

#[derive(Clone, Debug)]
pub struct Product {
    pub title: String,
    // Or why there is none, such as "Unavailable".
    pub price: Option<String>,
    pub vendor: Option<String>,
    // "Shop"
    pub button: Option<String>,
    pub picture: Option<String>,
    pub url: String,
}

impl OnWebsite {
    // `results` is the column with the video's title.
    pub(crate) fn read(results: &Value, primary: &Value, secondary: &Value) -> Self {
        let menu = &primary["videoActions"]["menuRenderer"];
        let entries = [&menu["topLevelButtons"], &menu["flexibleItems"], &menu["items"]];
        let entries: Vec<_> = entries.into_iter().flat_map(array).collect();
        let named =
            |icons: &[&str]| entries.iter().filter(|entry| has_icon(entry, icons)).find_map(|entry| name(entry));
        Self {
            clip: named(&["CONTENT_CUT"]),
            thanks: named(&["MONEY_HEART"]),
            hype: entries.iter().filter(|entry| is_hype(entry)).find_map(|entry| name(entry)),
            report: named(&["FLAG"]),
            join: join_label(&secondary["owner"]["videoOwnerRenderer"]["membershipButton"]),
            shop: find(results, "merchandiseShelfRenderer").and_then(Shop::read),
        }
    }
}

fn has_icon(entry: &Value, wanted: &[&str]) -> bool {
    let mut icons = Vec::new();
    ["iconType", "iconName", "imageName"].iter().for_each(|key| find_all(entry, key, &mut icons));
    icons.into_iter().filter_map(Value::as_str).any(|icon| wanted.contains(&icon))
}

// By its icon, or by what a click does.
fn is_hype(entry: &Value) -> bool {
    let starts_with =
        |word: &str, start: &str| word.get(..start.len()).is_some_and(|it| it.eq_ignore_ascii_case(start));
    let is_about_it = |word: &str| starts_with(word, "hype") && !starts_with(word, "hyper");
    match entry {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            let is_icon = matches!(key.as_str(), "iconType" | "iconName" | "imageName");
            is_about_it(key) || is_icon && value.as_str().is_some_and(is_about_it) || is_hype(value)
        }),
        Value::Array(items) => items.iter().any(is_hype),
        _ => false,
    }
}

fn name(entry: &Value) -> Option<String> {
    let entry = match &entry["menuFlexibleItemRenderer"]["menuItem"] {
        Value::Null => entry,
        item => item,
    };
    let body = entry.as_object()?.values().next()?;
    [&body["text"], &body["title"]].into_iter().find_map(text).filter(|name| !name.is_empty())
}

// A question to sign in is part of the button, with more buttons in it.
fn join_label(membership: &Value) -> Option<String> {
    let mut button = find(membership, "buttonRenderer").unwrap_or(&Value::Null);
    while button["buttonRenderer"].is_object() {
        button = &button["buttonRenderer"];
    }
    text(&button["text"])
        .or_else(|| text(&find(membership, "buttonViewModel")?["title"]))
        .filter(|label| !label.is_empty())
}

impl Shop {
    fn read(shelf: &Value) -> Option<Self> {
        let header = &shelf["header"]["sectionHeaderViewModel"];
        let title = text(&header["headline"]).or_else(|| text(&shelf["title"]))?;
        let products: Vec<_> = array(&shelf["items"]).iter().filter_map(Product::read).collect();
        let command = &header["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"];
        (!products.is_empty()).then(|| Self {
            title: title.trim().to_owned(),
            vendor: text(&header["sublabel"]),
            url: store(command),
            about: ShopNotice::read(&shelf["actionButton"]),
            products,
        })
    }
}

fn store(command: &Value) -> Option<String> {
    let path = command["commandMetadata"]["webCommandMetadata"]["url"].as_str()?;
    path.starts_with('/').then(|| format!("https://www.youtube.com{path}"))
}

impl ShopNotice {
    fn read(menu: &Value) -> Option<Self> {
        let entry = find(menu, "menuServiceItemRenderer")?;
        let message = find(&entry["serviceEndpoint"], "dialogMessage").map(RichText::read)?;
        Some(Self { label: text(&entry["text"])?, text: message }).filter(|notice| !notice.text.text.is_empty())
    }
}

impl Product {
    fn read(item: &Value) -> Option<Self> {
        let item = &item["merchandiseItemRenderer"];
        let command = &item["buttonCommand"];
        let commands = array(&command["commandExecutorCommand"]["commands"]);
        let Target::Web(url) = commands
            .iter()
            .chain([command])
            .filter(|command| command["urlEndpoint"].is_object())
            .find_map(|command| target(command, ""))?
        else {
            return None;
        };
        let given = |value: &Value| text(value).filter(|text| !text.is_empty());
        Some(Self {
            title: given(&item["title"])?,
            price: given(&item["priceReplacementText"]).or_else(|| given(&item["price"])),
            vendor: given(&item["fromVendorText"]).or_else(|| given(&item["vendorName"])),
            button: given(&item["buttonText"]),
            picture: image(&item["thumbnail"], 256),
            url,
        })
    }
}
