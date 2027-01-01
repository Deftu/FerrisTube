use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::artist::Artist;
use crate::cards::{Card, collect};
use crate::feed::SectionLink;
use crate::json::{array, find, find_all, number, text};
use crate::words::is_english;

#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub artist: Option<Artist>,
    pub sections: Vec<SearchSection>,
    pub filters: Vec<FilterGroup>,
    pub correction: Option<Correction>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SearchSection {
    // The results themselves have none.
    pub title: Option<String>,
    pub is_grid: bool,
    pub cards: Vec<Card>,
    // How many are shown before "Show more".
    pub collapsed_count: Option<usize>,
    // Reads like "+8 more". Nothing in English, where the apps have their own.
    pub rest_label: Option<String>,
    // "View all posts"
    pub more: Option<SectionLink>,
}

#[derive(Clone, Debug)]
pub struct FilterGroup {
    pub name: String,
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub name: String,
    pub is_selected: bool,
    // For `YouTube::search`. Turns the filter on, or off if it's selected, and keeps the others.
    pub params: Option<String>,
}

// "Showing results for `query`", or "Did you mean: `query`".
#[derive(Clone, Debug)]
pub struct Correction {
    pub label: String,
    pub query: String,
    // "Search instead for" what was typed.
    pub original: Option<OriginalSearch>,
}

#[derive(Clone, Debug)]
pub struct OriginalSearch {
    pub label: String,
    pub query: String,
    pub params: Option<String>,
}

impl YouTube {
    // `params` comes from `Filter::params` or `OriginalSearch::params`.
    pub async fn search(&self, query: &str, params: Option<&str>) -> Result<SearchResults> {
        let mut body = json!({"query": query});
        if let Some(params) = params {
            body["params"] = json!(params);
        }
        let response = self.web("search", body).await.context("searching")?;
        let page = &response["contents"]["twoColumnSearchResultsRenderer"]["primaryContents"];
        let mut results = SearchResults::read(array(&page["sectionListRenderer"]["contents"]), &response);
        let mut groups = Vec::new();
        find_all(&response["header"], "searchFilterGroupRenderer", &mut groups);
        if groups.is_empty() {
            find_all(&page["sectionListRenderer"]["subMenu"], "searchFilterGroupRenderer", &mut groups);
        }
        results.filters = groups.into_iter().filter_map(FilterGroup::read).collect();
        if is_english(&self.config().await?.language) {
            results.sections.iter_mut().for_each(|section| section.rest_label = None);
        }
        Ok(results)
    }

    // `token` comes from `SearchResults::next`.
    pub async fn more_results(&self, token: &str) -> Result<SearchResults> {
        let response = self.web("search", json!({"continuation": token})).await.context("loading more results")?;
        let mut added = array(&response["onResponseReceivedCommands"])
            .iter()
            .filter_map(|command| command["appendContinuationItemsAction"]["continuationItems"].as_array());
        Ok(SearchResults::read(added.next().map_or(&[], Vec::as_slice), &response))
    }
}

impl SearchResults {
    fn read(contents: &[Value], response: &Value) -> Self {
        let mut results = Self::default();
        for content in contents {
            for item in array(&content["itemSectionRenderer"]["contents"]) {
                if item["officialCardViewModel"].is_object() {
                    results.artist = Artist::read(item, response);
                } else {
                    results.add(item);
                }
            }
            if let Some(token) = find(&content["continuationItemRenderer"], "token").and_then(Value::as_str) {
                results.next = Some(token.to_owned());
            }
        }
        results
    }

    fn add(&mut self, item: &Value) {
        if let Some(correction) = Correction::read(item) {
            self.correction = Some(correction);
            return;
        }
        let mut cards = Vec::new();
        collect(item, &mut cards);
        if cards.is_empty() {
            return;
        }
        let (shelf, grid, reels) = (&item["shelfRenderer"], &item["gridShelfViewModel"], &item["reelShelfRenderer"]);
        let (title, collapsed_count) = if shelf.is_object() {
            (text(&shelf["title"]), &shelf["content"]["verticalListRenderer"]["collapsedItemCount"])
        } else if grid.is_object() {
            (text(&grid["header"]["sectionHeaderViewModel"]["headline"]), &grid["minCollapsedItemCount"])
        } else {
            (text(&reels["title"]), &Value::Null)
        };
        match self.sections.last_mut().filter(|section| title.is_none() && section.title.is_none()) {
            Some(section) => section.cards.extend(cards),
            None => self.sections.push(SearchSection {
                title,
                is_grid: grid.is_object() || reels.is_object(),
                cards,
                collapsed_count: number(collapsed_count).map(|count| count as usize),
                rest_label: text(&shelf["content"]["verticalListRenderer"]["collapsedStateButtonText"]),
                more: find(item, "buttonCardViewModel").and_then(SectionLink::read_card),
            }),
        }
    }
}

impl FilterGroup {
    fn read(group: &Value) -> Option<Self> {
        let filters = array(&group["filters"]).iter().filter_map(|filter| {
            let filter = &filter["searchFilterRenderer"];
            let params = find(&filter["navigationEndpoint"], "searchEndpoint").map(|search| &search["params"]);
            Some(Filter {
                name: text(&filter["label"])?,
                is_selected: filter["status"] == "FILTER_STATUS_SELECTED",
                params: params.and_then(Value::as_str).map(str::to_owned),
            })
        });
        Some(Self { name: text(&group["title"])?, filters: filters.collect() })
    }
}

// Whether the params of a search or a filter leave nothing but Shorts. A filter's name is in the person's language.
pub fn asks_for_shorts(params: &str) -> bool {
    const TYPE_IS_SHORT: [u8; 2] = [0x10, 9];
    let message = URL_SAFE.decode(params.replace("%3D", "=")).unwrap_or_default();
    message.windows(2).any(|part| part == TYPE_IS_SHORT)
}

impl Correction {
    fn read(item: &Value) -> Option<Self> {
        let shown = &item["showingResultsForRenderer"];
        if shown.is_object() {
            let original = &shown["originalQueryEndpoint"]["searchEndpoint"];
            return Some(Self {
                label: text(&shown["showingResultsFor"])?,
                query: text(&shown["correctedQuery"])?,
                original: text(&shown["originalQuery"]).zip(text(&shown["searchInsteadFor"])).map(|(query, label)| {
                    OriginalSearch { label, query, params: original["params"].as_str().map(str::to_owned) }
                }),
            });
        }
        // With the results for what was typed among those for the corrected search.
        let included = &item["includingResultsForRenderer"];
        if included.is_object() {
            let original = &included["originalQueryEndpoint"]["searchEndpoint"];
            return Some(Self {
                label: text(&included["includingResultsFor"])?,
                query: text(&included["correctedQuery"])?,
                original: text(&included["originalQuery"]).zip(text(&included["searchOnlyFor"])).map(
                    |(query, label)| OriginalSearch {
                        label,
                        query,
                        params: original["params"].as_str().map(str::to_owned),
                    },
                ),
            });
        }
        let meant = &item["didYouMeanRenderer"];
        Some(Self { label: text(&meant["didYouMean"])?, query: text(&meant["correctedQuery"])?, original: None })
    }
}
