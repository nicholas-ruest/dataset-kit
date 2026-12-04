//! Selection-boundary calibration auditing.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One scored item observed at one decision boundary.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub item_id: String,
    pub boundary: String,
    pub score: f64,
    pub selected: bool,
    pub outcome: Option<u8>,
}

/// Thresholds used to classify each decision boundary.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct AuditConfig {
    pub bins: usize,
    pub min_labels: usize,
    pub max_ece: f64,
    pub min_outcome_coverage: f64,
    pub min_selection_coverage: f64,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            bins: 10,
            min_labels: 20,
            max_ece: 0.08,
            min_outcome_coverage: 0.8,
            min_selection_coverage: 0.05,
        }
    }
}

/// A calibration bin with score and outcome aggregates.
#[derive(Debug, Clone, Serialize)]
pub struct CalibrationBin {
    pub lower: f64,
    pub upper: f64,
    pub count: usize,
    pub mean_score: f64,
    pub outcome_rate: f64,
    pub absolute_gap: f64,
}

/// Calibration metrics for a labeled population.
#[derive(Debug, Clone, Serialize)]
pub struct CalibrationMetrics {
    pub samples: usize,
    pub ece: f64,
    pub brier: f64,
    pub mean_score: f64,
    pub outcome_rate: f64,
    pub bins: Vec<CalibrationBin>,
}

/// Evidence state assigned to a decision boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BoundaryState {
    CalibratedAtBoundary,
    ReviewRequired,
    TransferUnverified,
    CoverageIncomplete,
    VacuousSafe,
}

impl BoundaryState {
    #[must_use]
    pub const fn is_ready(self) -> bool {
        matches!(self, Self::CalibratedAtBoundary)
    }
}

impl std::fmt::Display for BoundaryState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::CalibratedAtBoundary => "CALIBRATED_AT_BOUNDARY",
            Self::ReviewRequired => "REVIEW_REQUIRED",
            Self::TransferUnverified => "TRANSFER_UNVERIFIED",
            Self::CoverageIncomplete => "COVERAGE_INCOMPLETE",
            Self::VacuousSafe => "VACUOUS_SAFE",
        };
        formatter.write_str(text)
    }
}

/// Audit result for one named selection boundary.
#[derive(Debug, Clone, Serialize)]
pub struct BoundaryReport {
    pub boundary: String,
    pub candidates: usize,
    pub selected: usize,
    pub selection_coverage: f64,
    pub outcome_coverage: f64,
    pub selected_outcome_coverage: f64,
    pub candidate_metrics: Option<CalibrationMetrics>,
    pub selected_metrics: Option<CalibrationMetrics>,
    pub ece_delta: Option<f64>,
    pub state: BoundaryState,
    pub reasons: Vec<String>,
}

/// Complete deterministic audit result.
#[derive(Debug, Clone, Serialize)]
pub struct AuditReport {
    pub config: AuditConfig,
    pub rows: usize,
    pub unique_items: usize,
    pub boundaries: Vec<BoundaryReport>,
}

impl AuditReport {
    #[must_use]
    pub fn requires_review(&self) -> bool {
        self.boundaries
            .iter()
            .any(|report| !report.state.is_ready())
    }
}

#[derive(Debug, Error)]
pub enum AuditError {
    #[error("could not parse CSV: {0}")]
    Csv(#[from] csv::Error),
    #[error("invalid audit configuration: {0}")]
    InvalidConfig(String),
    #[error("row {row}: {message}")]
    InvalidObservation { row: usize, message: String },
    #[error("duplicate item/boundary pair: item '{item_id}' at boundary '{boundary}'")]
    DuplicateObservation { item_id: String, boundary: String },
    #[error("the input contains no observations")]
    EmptyInput,
}

/// Parse observations from CSV and audit every boundary.
pub fn audit_csv<R: Read>(reader: R, config: AuditConfig) -> Result<AuditReport, AuditError> {
    validate_config(config)?;

    let mut csv_reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(reader);
    let mut observations = Vec::new();

    for (index, record) in csv_reader.deserialize::<Observation>().enumerate() {
        let observation = record?;
        validate_observation(&observation, index + 2)?;
        observations.push(observation);
    }

    audit_observations(&observations, config)
}

/// Audit already-parsed observations.
pub fn audit_observations(
    observations: &[Observation],
    config: AuditConfig,
) -> Result<AuditReport, AuditError> {
    validate_config(config)?;
    if observations.is_empty() {
        return Err(AuditError::EmptyInput);
    }

    let mut grouped: BTreeMap<&str, Vec<&Observation>> = BTreeMap::new();
    let mut item_ids = HashSet::new();
    let mut seen = HashSet::new();
    for (index, observation) in observations.iter().enumerate() {
        validate_observation(observation, index + 1)?;
        if !seen.insert((observation.item_id.as_str(), observation.boundary.as_str())) {
            return Err(AuditError::DuplicateObservation {
                item_id: observation.item_id.clone(),
                boundary: observation.boundary.clone(),
            });
        }
        grouped
            .entry(observation.boundary.as_str())
            .or_default()
            .push(observation);
        item_ids.insert(observation.item_id.as_str());
    }

    let boundaries = grouped
        .into_iter()
        .map(|(boundary, rows)| audit_boundary(boundary, &rows, config))
        .collect();

    Ok(AuditReport {
        config,
        rows: observations.len(),
        unique_items: item_ids.len(),
        boundaries,
    })
}

fn validate_config(config: AuditConfig) -> Result<(), AuditError> {
    if config.bins == 0 || config.bins > 100 {
        return Err(AuditError::InvalidConfig(
            "bins must be between 1 and 100".to_owned(),
        ));
    }
    if config.min_labels == 0 {
        return Err(AuditError::InvalidConfig(
            "min-labels must be at least 1".to_owned(),
        ));
    }
    for (name, value) in [
        ("max-ece", config.max_ece),
        ("min-outcome-coverage", config.min_outcome_coverage),
        ("min-selection-coverage", config.min_selection_coverage),
    ] {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(AuditError::InvalidConfig(format!(
                "{name} must be a finite number from 0 to 1"
            )));
        }
    }
    Ok(())
}

fn validate_observation(observation: &Observation, row: usize) -> Result<(), AuditError> {
    if observation.item_id.trim().is_empty() {
        return Err(AuditError::InvalidObservation {
            row,
            message: "item_id cannot be empty".to_owned(),
        });
    }
    if observation.boundary.trim().is_empty() {
        return Err(AuditError::InvalidObservation {
            row,
            message: "boundary cannot be empty".to_owned(),
        });
    }
    if !observation.score.is_finite() || !(0.0..=1.0).contains(&observation.score) {
        return Err(AuditError::InvalidObservation {
            row,
            message: "score must be a finite number from 0 to 1".to_owned(),
        });
    }
    if observation.outcome.is_some_and(|outcome| outcome > 1) {
        return Err(AuditError::InvalidObservation {
            row,
            message: "outcome must be 0, 1, or empty".to_owned(),
        });
    }
    Ok(())
}

fn audit_boundary(boundary: &str, rows: &[&Observation], config: AuditConfig) -> BoundaryReport {
    let candidates = rows.len();
    let selected_rows: Vec<_> = rows.iter().copied().filter(|row| row.selected).collect();
    let selected = selected_rows.len();
    let candidate_labeled: Vec<_> = rows
        .iter()
        .filter_map(|row| row.outcome.map(|outcome| (row.score, outcome)))
        .collect();
    let selected_labeled: Vec<_> = selected_rows
        .iter()
        .filter_map(|row| row.outcome.map(|outcome| (row.score, outcome)))
        .collect();

    let selection_coverage = ratio(selected, candidates);
    let outcome_coverage = ratio(candidate_labeled.len(), candidates);
    let selected_outcome_coverage = ratio(selected_labeled.len(), selected);
    let candidate_metrics = calibration_metrics(&candidate_labeled, config.bins);
    let selected_metrics = calibration_metrics(&selected_labeled, config.bins);
    let ece_delta = candidate_metrics
        .as_ref()
        .zip(selected_metrics.as_ref())
        .map(|(candidate, survivor)| survivor.ece - candidate.ece);

    let mut reasons = Vec::new();
    let state = if selected == 0 || selection_coverage < config.min_selection_coverage {
        reasons.push(format!(
            "selection coverage {:.1}% is below the {:.1}% floor",
            selection_coverage * 100.0,
            config.min_selection_coverage * 100.0
        ));
        BoundaryState::VacuousSafe
    } else if outcome_coverage < config.min_outcome_coverage
        || selected_outcome_coverage < config.min_outcome_coverage
    {
        reasons.push(format!(
            "outcome coverage is {:.1}% overall and {:.1}% among selected items; both must reach {:.1}%",
            outcome_coverage * 100.0,
            selected_outcome_coverage * 100.0,
            config.min_outcome_coverage * 100.0
        ));
        BoundaryState::CoverageIncomplete
    } else if selected_labeled.len() < config.min_labels {
        reasons.push(format!(
            "only {} selected outcomes are labeled; {} are required",
            selected_labeled.len(),
            config.min_labels
        ));
        BoundaryState::TransferUnverified
    } else if selected_metrics
        .as_ref()
        .is_some_and(|metrics| metrics.ece <= config.max_ece)
    {
        reasons.push(format!(
            "selected-population ECE is at or below {:.4}",
            config.max_ece
        ));
        BoundaryState::CalibratedAtBoundary
    } else {
        let observed = selected_metrics.as_ref().map_or(0.0, |metrics| metrics.ece);
        reasons.push(format!(
            "selected-population ECE {observed:.4} exceeds {:.4}",
            config.max_ece
        ));
        BoundaryState::ReviewRequired
    };

    BoundaryReport {
        boundary: boundary.to_owned(),
        candidates,
        selected,
        selection_coverage,
        outcome_coverage,
        selected_outcome_coverage,
        candidate_metrics,
        selected_metrics,
        ece_delta,
        state,
        reasons,
    }
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn calibration_metrics(values: &[(f64, u8)], bin_count: usize) -> Option<CalibrationMetrics> {
    if values.is_empty() {
        return None;
    }

    let mut buckets = vec![(0_usize, 0.0_f64, 0.0_f64); bin_count];
    let mut score_sum = 0.0;
    let mut outcome_sum = 0.0;
    let mut brier_sum = 0.0;

    for &(score, outcome) in values {
        let index = if score == 1.0 {
            bin_count - 1
        } else {
            (score * bin_count as f64).floor() as usize
        };
        let bucket = &mut buckets[index];
        bucket.0 += 1;
        bucket.1 += score;
        bucket.2 += f64::from(outcome);
        score_sum += score;
        outcome_sum += f64::from(outcome);
        brier_sum += (score - f64::from(outcome)).powi(2);
    }

    let sample_count = values.len();
    let width = 1.0 / bin_count as f64;
    let bins: Vec<_> = buckets
        .into_iter()
        .enumerate()
        .filter(|(_, (count, _, _))| *count > 0)
        .map(|(index, (count, scores, outcomes))| {
            let mean_score = scores / count as f64;
            let outcome_rate = outcomes / count as f64;
            CalibrationBin {
                lower: index as f64 * width,
                upper: (index + 1) as f64 * width,
                count,
                mean_score,
                outcome_rate,
                absolute_gap: (mean_score - outcome_rate).abs(),
            }
        })
        .collect();
    let ece = bins
        .iter()
        .map(|bin| ratio(bin.count, sample_count) * bin.absolute_gap)
        .sum();

    Some(CalibrationMetrics {
        samples: sample_count,
        ece,
        brier: brier_sum / sample_count as f64,
        mean_score: score_sum / sample_count as f64,
        outcome_rate: outcome_sum / sample_count as f64,
        bins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AuditConfig {
        AuditConfig {
            bins: 2,
            min_labels: 2,
            max_ece: 0.1,
            min_outcome_coverage: 0.75,
            min_selection_coverage: 0.2,
        }
    }

    fn observation(id: &str, score: f64, selected: bool, outcome: Option<u8>) -> Observation {
        Observation {
            item_id: id.to_owned(),
            boundary: "route".to_owned(),
            score,
            selected,
            outcome,
        }
    }

    #[test]
    fn calibrated_selected_population_is_ready() {
        let rows = vec![
            observation("a", 0.0, true, Some(0)),
            observation("b", 1.0, true, Some(1)),
            observation("c", 0.0, false, Some(0)),
            observation("d", 1.0, false, Some(1)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        let boundary = &report.boundaries[0];
        assert_eq!(boundary.state, BoundaryState::CalibratedAtBoundary);
        assert_eq!(boundary.selected_metrics.as_ref().unwrap().ece, 0.0);
        assert!(!report.requires_review());
    }

    #[test]
    fn miscalibrated_survivors_require_review() {
        let rows = vec![
            observation("a", 0.9, true, Some(0)),
            observation("b", 0.8, true, Some(0)),
            observation("c", 0.1, false, Some(0)),
            observation("d", 0.9, false, Some(1)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        let boundary = &report.boundaries[0];
        assert_eq!(boundary.state, BoundaryState::ReviewRequired);
        assert!(boundary.ece_delta.unwrap() > 0.0);
        assert!(report.requires_review());
    }

    #[test]
    fn missing_selected_outcomes_are_coverage_incomplete() {
        let rows = vec![
            observation("a", 0.9, true, None),
            observation("b", 0.8, true, Some(1)),
            observation("c", 0.1, false, Some(0)),
            observation("d", 0.2, false, Some(0)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        assert_eq!(
            report.boundaries[0].state,
            BoundaryState::CoverageIncomplete
        );
    }

    #[test]
    fn too_few_labels_make_transfer_unverified() {
        let rows = vec![
            observation("a", 1.0, true, Some(1)),
            observation("b", 0.0, false, Some(0)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        assert_eq!(
            report.boundaries[0].state,
            BoundaryState::TransferUnverified
        );
    }

    #[test]
    fn zero_selection_is_vacuous_safe() {
        let rows = vec![
            observation("a", 0.1, false, Some(0)),
            observation("b", 0.9, false, Some(1)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        assert_eq!(report.boundaries[0].state, BoundaryState::VacuousSafe);
    }

    #[test]
    fn csv_rejects_duplicate_item_boundary_pairs() {
        let input =
            "item_id,boundary,score,selected,outcome\na,route,0.5,true,1\na,route,0.6,false,0\n";
        let error = audit_csv(input.as_bytes(), config()).unwrap_err();
        assert!(matches!(error, AuditError::DuplicateObservation { .. }));
    }

    #[test]
    fn parsed_api_rejects_duplicate_item_boundary_pairs() {
        let rows = vec![
            observation("a", 0.5, true, Some(1)),
            observation("a", 0.6, false, Some(0)),
        ];
        let error = audit_observations(&rows, config()).unwrap_err();
        assert!(matches!(error, AuditError::DuplicateObservation { .. }));
    }

    #[test]
    fn csv_rejects_scores_outside_probability_range() {
        let input = "item_id,boundary,score,selected,outcome\na,route,1.5,true,1\n";
        let error = audit_csv(input.as_bytes(), config()).unwrap_err();
        assert!(matches!(error, AuditError::InvalidObservation { .. }));
    }

    #[test]
    fn report_serializes_stable_state_names() {
        let rows = vec![
            observation("a", 0.0, true, Some(0)),
            observation("b", 1.0, true, Some(1)),
        ];
        let report = audit_observations(&rows, config()).unwrap();
        let json = serde_json::to_string(&report).unwrap();
        assert!(json.contains("CALIBRATED_AT_BOUNDARY"));
        assert!(json.contains("\"unique_items\":2"));
    }
}

/// Command-line adapter shared with dataset-kit.
pub mod cli;
