// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG; listed the SSH profiles.

use fuzzy_match::{FuzzyMatchResult, match_indices_case_insensitive};
use warp_search_core::data_source::{Query, QueryResult};
use warp_search_core::mixer::{DataSourceRunErrorWrapper, SyncDataSource};
use warpui::{AppContext, Entity, SingletonEntity};
use zap_ng_ssh_manager::profiles::{Profile, SelectorAction, selector_options};

use super::SshProfileSearchItem;
use crate::search::command_palette::mixer::CommandPaletteItemAction;
use crate::ssh_profiles::SshProfiles;

/// How much a match on a profile counts beside the palette's other sources.
const SCORE_BOOST: i64 = 4;

#[derive(Default)]
pub struct SshProfilesDataSource;

impl SshProfilesDataSource {
    pub fn new() -> Self {
        Self
    }

    /// The profiles the palette offers, each with its description (who it logs in as and
    /// where): the ones the selector lists, so the user's own and the built-in ones, without
    /// the template and the hidden ones.
    pub(crate) fn listed(profiles: &SshProfiles) -> Vec<(Profile, String)> {
        selector_options(profiles.document(), profiles.builtins(), &[])
            .into_iter()
            .filter_map(|option| match option.action {
                SelectorAction::Launch(profile) => Some((profile, option.description)),
                _ => None,
            })
            .collect()
    }

    /// The items `text` leaves of `listed`: all of them when nothing is typed, otherwise
    /// those whose name or description matches.
    pub(crate) fn matching(
        listed: Vec<(Profile, String)>,
        text: &str,
    ) -> Vec<SshProfileSearchItem> {
        listed
            .into_iter()
            .filter_map(|(profile, description)| {
                let mut match_result = if text.is_empty() {
                    FuzzyMatchResult::no_match()
                } else {
                    let haystack = format!("{} {description}", profile.name);
                    match_indices_case_insensitive(&haystack, text)?
                };
                match_result.score *= SCORE_BOOST;
                Some(SshProfileSearchItem::new(
                    profile,
                    description,
                    match_result,
                ))
            })
            .collect()
    }
}

impl Entity for SshProfilesDataSource {
    type Event = ();
}

impl SyncDataSource for SshProfilesDataSource {
    type Action = CommandPaletteItemAction;

    fn run_query(
        &self,
        query: &Query,
        app: &AppContext,
    ) -> Result<Vec<QueryResult<Self::Action>>, DataSourceRunErrorWrapper> {
        let listed = Self::listed(SshProfiles::as_ref(app));
        Ok(Self::matching(listed, query.text.as_str())
            .into_iter()
            .map(Into::into)
            .collect())
    }
}

#[cfg(test)]
#[path = "data_source_tests.rs"]
mod tests;
