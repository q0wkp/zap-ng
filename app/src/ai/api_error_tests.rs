// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::ai::byop_readiness::{BlockedByopReadinessError, ReadinessCategory};

#[test]
fn byop_blocked_readiness_error_is_not_retryable() {
    let error = AIApiError::Other(
        BlockedByopReadinessError::new(ReadinessCategory::MissingResultWithoutRepairSource).into(),
    );

    assert!(!error.is_retryable());
}

#[test]
fn byop_incomplete_summary_error_is_not_retryable() {
    let error = AIApiError::Other(
        crate::ai::byop_compaction::commit::IncompleteSummaryError::new("it is empty").into(),
    );

    assert!(!error.is_retryable());
}
