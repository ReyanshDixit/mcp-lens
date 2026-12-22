use serde_json::Value;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PricingModel {
    Token {
        prompt_rate_per_million_micro_cents: i64,
        completion_rate_per_million_micro_cents: i64,
    },
    Fixed {
        cost_micro_cents: i64,
    },
    Duration {
        rate_per_second_micro_cents: i64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostSource {
    Annotation,
    PricingModel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CostAnnotation {
    pub total_micro_cents: Option<i64>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum PricingError {
    #[error("negative cost: {0}")]
    NegativeCost(i64),
    #[error("negative token count: prompt={prompt}, completion={completion}")]
    NegativeTokens { prompt: i64, completion: i64 },
    #[error("negative duration: {0}")]
    NegativeDuration(i64),
    #[error("invalid negative rate: {0}")]
    InvalidRate(i64),
    #[error("missing token counts for tool {tool_name}")]
    MissingTokens { tool_name: String },
    #[error("pricing arithmetic overflow")]
    Overflow,
    #[error("unsupported currency: {0}")]
    UnsupportedCurrency(String),
}

pub fn round_half_up(a: i128, b: i128) -> Result<i64, PricingError> {
    if a < 0 || b <= 0 {
        return Err(PricingError::Overflow);
    }
    let rounded = a.checked_add(b / 2).ok_or(PricingError::Overflow)? / b;
    i64::try_from(rounded).map_err(|_| PricingError::Overflow)
}

fn nonnegative_rate(rate: i64) -> Result<i128, PricingError> {
    if rate < 0 {
        return Err(PricingError::InvalidRate(rate));
    }
    Ok(i128::from(rate))
}

fn bucket(units: i128, rate: i128, divisor: i128) -> Result<i64, PricingError> {
    round_half_up(
        units.checked_mul(rate).ok_or(PricingError::Overflow)?,
        divisor,
    )
}

pub fn compute_cost(
    model: &PricingModel,
    annotation: Option<&CostAnnotation>,
    duration_ms: u64,
    tool_name: &str,
) -> Result<(i64, CostSource, Option<PricingModel>), PricingError> {
    let annotation = annotation.filter(|annotation| {
        annotation
            .currency
            .as_deref()
            .is_none_or(|currency| currency.eq_ignore_ascii_case("USD"))
    });
    if let Some(total) = annotation.and_then(|annotation| annotation.total_micro_cents) {
        if total < 0 {
            return Err(PricingError::NegativeCost(total));
        }
        return Ok((total, CostSource::Annotation, None));
    }
    let cost = match model {
        PricingModel::Fixed { cost_micro_cents } => {
            nonnegative_rate(*cost_micro_cents)?;
            *cost_micro_cents
        }
        PricingModel::Duration {
            rate_per_second_micro_cents,
        } => bucket(
            i128::from(duration_ms),
            nonnegative_rate(*rate_per_second_micro_cents)?,
            1000,
        )?,
        PricingModel::Token {
            prompt_rate_per_million_micro_cents,
            completion_rate_per_million_micro_cents,
        } => {
            let prompt_rate = nonnegative_rate(*prompt_rate_per_million_micro_cents)?;
            let completion_rate = nonnegative_rate(*completion_rate_per_million_micro_cents)?;
            let (prompt, completion) = annotation
                .and_then(|annotation| annotation.prompt_tokens.zip(annotation.completion_tokens))
                .ok_or_else(|| PricingError::MissingTokens {
                    tool_name: tool_name.to_owned(),
                })?;
            if prompt < 0 || completion < 0 {
                return Err(PricingError::NegativeTokens { prompt, completion });
            }
            let prompt_cost = bucket(i128::from(prompt), prompt_rate, 1_000_000)?;
            let completion_cost = bucket(i128::from(completion), completion_rate, 1_000_000)?;
            let combined = i128::from(prompt_cost)
                .checked_add(i128::from(completion_cost))
                .ok_or(PricingError::Overflow)?;
            i64::try_from(combined).map_err(|_| PricingError::Overflow)?
        }
    };
    Ok((cost, CostSource::PricingModel, Some(model.clone())))
}

impl CostAnnotation {
    pub fn parse(cost: Option<&Value>, server_name: &str, tool_name: &str) -> Self {
        fn number(cost: &serde_json::Map<String, Value>, key: &str) -> Result<Option<i64>, ()> {
            cost.get(key)
                .map(|value| value.as_i64().ok_or(()))
                .transpose()
        }

        fn parse_object(cost: &Value) -> Result<CostAnnotation, String> {
            let object = cost.as_object().ok_or("cost must be an object")?;
            let currency = object
                .get("currency")
                .map(|value| {
                    value
                        .as_str()
                        .map(str::to_owned)
                        .ok_or("currency must be a string")
                })
                .transpose()?;
            if let Some(currency) = &currency
                && !currency.eq_ignore_ascii_case("USD")
            {
                return Err(PricingError::UnsupportedCurrency(currency.clone()).to_string());
            }
            Ok(CostAnnotation {
                total_micro_cents: number(object, "total_micro_cents")
                    .map_err(|_| "total_micro_cents must be an i64 integer")?,
                prompt_tokens: number(object, "prompt_tokens")
                    .map_err(|_| "prompt_tokens must be an i64 integer")?,
                completion_tokens: number(object, "completion_tokens")
                    .map_err(|_| "completion_tokens must be an i64 integer")?,
                currency,
            })
        }
        let Some(cost) = cost else {
            return Self::default();
        };
        match parse_object(cost) {
            Ok(annotation) => annotation,
            Err(error) => {
                tracing::warn!(%server_name, %tool_name, %error, "ignoring invalid downstream cost annotation");
                Self::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn token_model() -> PricingModel {
        PricingModel::Token {
            prompt_rate_per_million_micro_cents: 300_000_000,
            completion_rate_per_million_micro_cents: 1_500_000_000,
        }
    }

    fn tokens(prompt: i64, completion: i64) -> CostAnnotation {
        CostAnnotation {
            prompt_tokens: Some(prompt),
            completion_tokens: Some(completion),
            ..Default::default()
        }
    }

    fn fixed(cost_micro_cents: i64) -> PricingModel {
        PricingModel::Fixed { cost_micro_cents }
    }

    fn duration(rate_per_second_micro_cents: i64) -> PricingModel {
        PricingModel::Duration {
            rate_per_second_micro_cents,
        }
    }

    #[test]
    fn token_cost_exact_and_zero() {
        let model = token_model();
        assert_eq!(
            compute_cost(&model, Some(&tokens(1000, 500)), 0, "extract"),
            Ok((1_050_000, CostSource::PricingModel, Some(model.clone())))
        );
        assert_eq!(
            compute_cost(&model, Some(&tokens(0, 0)), 0, "extract")
                .unwrap()
                .0,
            0
        );
        let fractional = PricingModel::Token {
            prompt_rate_per_million_micro_cents: 7_500_000,
            completion_rate_per_million_micro_cents: 0,
        };
        assert_eq!(
            compute_cost(&fractional, Some(&tokens(1, 0)), 0, "extract")
                .unwrap()
                .0,
            8
        );
    }

    #[test]
    fn missing_and_negative_tokens_and_rates() {
        let model = token_model();
        let missing = PricingError::MissingTokens {
            tool_name: "extract".into(),
        };
        assert_eq!(
            compute_cost(&model, None, 0, "extract"),
            Err(missing.clone())
        );
        assert_eq!(
            compute_cost(
                &model,
                Some(&CostAnnotation {
                    prompt_tokens: Some(10),
                    ..Default::default()
                }),
                0,
                "extract"
            ),
            Err(missing)
        );
        assert_eq!(
            compute_cost(&model, Some(&tokens(-1, 0)), 0, "extract"),
            Err(PricingError::NegativeTokens {
                prompt: -1,
                completion: 0
            })
        );
        let invalid = PricingModel::Token {
            prompt_rate_per_million_micro_cents: 1,
            completion_rate_per_million_micro_cents: -5,
        };
        assert_eq!(
            compute_cost(&invalid, Some(&tokens(0, 0)), 0, "extract"),
            Err(PricingError::InvalidRate(-5))
        );
    }

    #[test]
    fn checked_overflow_and_large_representable_product() {
        let large = PricingModel::Token {
            prompt_rate_per_million_micro_cents: i64::MAX,
            completion_rate_per_million_micro_cents: 1,
        };
        assert_eq!(
            compute_cost(&large, Some(&tokens(i64::MAX, 0)), 0, "call"),
            Err(PricingError::Overflow)
        );
        let small = PricingModel::Token {
            prompt_rate_per_million_micro_cents: 1,
            completion_rate_per_million_micro_cents: 0,
        };
        assert_eq!(
            compute_cost(&small, Some(&tokens(i64::MAX, 0)), 0, "call")
                .unwrap()
                .0,
            9_223_372_036_855
        );
        let sum = PricingModel::Token {
            prompt_rate_per_million_micro_cents: i64::MAX,
            completion_rate_per_million_micro_cents: i64::MAX,
        };
        assert_eq!(
            compute_cost(&sum, Some(&tokens(1_000_000, 1_000_000)), 0, "call"),
            Err(PricingError::Overflow)
        );
        assert_eq!(
            compute_cost(&duration(i64::MAX), None, u64::MAX, "call"),
            Err(PricingError::Overflow)
        );
        assert_eq!(round_half_up(i128::MAX, 2), Err(PricingError::Overflow));
    }

    #[test]
    fn fixed_and_duration_pricing() {
        assert_eq!(
            compute_cost(&fixed(100_000), None, 0, "echo"),
            Ok((100_000, CostSource::PricingModel, Some(fixed(100_000))))
        );
        assert_eq!(
            compute_cost(&fixed(-2), None, 0, "echo"),
            Err(PricingError::InvalidRate(-2))
        );
        assert_eq!(
            compute_cost(&duration(5_000_000), None, 1500, "echo")
                .unwrap()
                .0,
            7_500_000
        );
        assert_eq!(
            compute_cost(&duration(5_000_000), None, 0, "echo")
                .unwrap()
                .0,
            0
        );
        assert_eq!(
            compute_cost(&duration(-1), None, 10, "echo"),
            Err(PricingError::InvalidRate(-1))
        );
        assert_eq!(
            compute_cost(&duration(27_778), None, 5001, "echo")
                .unwrap()
                .0,
            138_918
        );
        assert_eq!(compute_cost(&duration(500), None, 1, "echo").unwrap().0, 1);
        assert_eq!(round_half_up(499, 1000), Ok(0));
    }

    #[test]
    fn annotation_wins_and_negative_total_is_rejected() {
        let annotation = CostAnnotation {
            total_micro_cents: Some(42),
            ..Default::default()
        };
        assert_eq!(
            compute_cost(&fixed(-1), Some(&annotation), 0, "echo"),
            Ok((42, CostSource::Annotation, None))
        );
        let negative = CostAnnotation {
            total_micro_cents: Some(-42),
            ..Default::default()
        };
        assert_eq!(
            compute_cost(&fixed(5), Some(&negative), 0, "echo"),
            Err(PricingError::NegativeCost(-42))
        );
    }

    #[test]
    fn malformed_annotation_and_currencies() {
        for bad in [
            json!("wrong"),
            json!({"total_micro_cents":"4"}),
            json!({"prompt_tokens":1.25}),
            json!({"total_micro_cents":9,"completion_tokens":null}),
            json!({"total_micro_cents":99,"currency":"EUR"}),
        ] {
            let annotation = CostAnnotation::parse(Some(&bad), "server", "echo");
            assert_eq!(annotation, CostAnnotation::default());
            assert_eq!(
                compute_cost(&fixed(55), Some(&annotation), 0, "echo")
                    .unwrap()
                    .0,
                55
            );
        }
        let valid = CostAnnotation::parse(
            Some(&json!({"total_micro_cents":91,"currency":"usd"})),
            "server",
            "echo",
        );
        assert_eq!(
            compute_cost(&fixed(55), Some(&valid), 0, "echo"),
            Ok((91, CostSource::Annotation, None))
        );
        assert_eq!(
            CostAnnotation::parse(None, "server", "echo"),
            CostAnnotation::default()
        );
    }
}
