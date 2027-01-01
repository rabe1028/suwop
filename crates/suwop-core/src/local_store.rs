use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::Value;
use std::path::Path;
use suwop_domain::analysis::{AnalysisBudget, AnalysisModel, EmbeddingInput};
use suwop_domain::connection::ConnectionSettings;
use suwop_domain::insight::{InsightKind, InsightResult};
use suwop_repository::analysis_store::{
    InferenceAdmission, Result, Store, UNSUPPORTED_CATALOG_VERSION,
};
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub root: String,
    pub command: Command,
}

#[derive(Deserialize)]
struct WireRequest<R, C> {
    root: R,
    command: C,
}

#[derive(Deserialize)]
struct CommandHeader {
    r#type: CommandKind,
}

impl Request {
    pub fn decode(input: &str) -> serde_json::Result<Self> {
        let header: WireRequest<IgnoredAny, CommandHeader> = serde_json::from_str(input)?;
        header.command.r#type.decode(input)
    }
}

macro_rules! commands {
    ($($name:ident $({$($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)?})?),* $(,)?) => {
        #[derive(Debug, Serialize, Deserialize)]
        #[serde(
            tag = "type",
            rename_all = "camelCase",
            rename_all_fields = "camelCase"
        )]
        pub enum Command {
            $($name $({$($(#[$attr])* $field: $ty),*})?),*
        }

        #[derive(Deserialize)]
        #[serde(variant_identifier, rename_all = "camelCase")]
        enum CommandKind {
            $($name),*
        }

        impl CommandKind {
            fn decode(self, input: &str) -> serde_json::Result<Request> {
                match self {
                    $(Self::$name => commands!(@decode input, $name $({$($(#[$attr])* $field: $ty),*})?)),*
                }
            }
        }
    };
    (@decode $input:ident, $name:ident $({$($(#[$attr:meta])* $field:ident: $ty:ty),*})?) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Payload {
            $($($(#[$attr])* $field: $ty),*)?
        }
        let WireRequest { root, command: Payload { $($($field),*)? } }: WireRequest<String, Payload> =
            serde_json::from_str($input)?;
        Ok(Request { root, command: Command::$name $({$($field),*})? })
    }};
}

commands! {
    CompatibleInferenceStatuses,
    SelectedInference,
    SelectInference {
        dimensions: u32,
    },
    InferenceSpec {
        dimensions: u32,
    },
    ConfigureInference {
        dimensions: u32,
        budget: u64,
    },
    SetInferenceBudget {
        model_key: String,
        budget: u64,
    },
    InferenceStatus {
        model_key: String,
    },
    FailInferenceJob {
        model_key: String,
        job_id: String,
        reason: String,
    },
    SkipFailedInference {
        model_key: String,
        job_id: String,
        budget: u64,
    },
    PauseInference {
        model_key: String,
        reason: Option<String>,
    },
    AdmitInference {
        model_key: String,
        resident: u64,
        available: u64,
        loaded: bool,
        pressure: bool,
        query: bool,
        #[serde(default)]
        preview: bool,
    },
    ProjectEmbedding {
        vector: Vec<f32>,
        dimensions: u32,
    },
    QueryTokens {
        text: String,
    },
    ImageTokens {
        soft_tokens: u32,
    },
    ValidateEmbeddingInput {
        expected: Box<suwop_repository::model::StoredAsset>,
        fresh: Box<suwop_repository::model::StoredAsset>,
        connection: Option<ConnectionSettings>,
    },
    Register {
        model: AnalysisModel,
        budget: AnalysisBudget,
    },
    Rebuild {
        model_key: String,
        budget: AnalysisBudget,
    },
    Pause {
        model_key: String,
    },
    Resume {
        model_key: String,
    },
    Pending {
        model_key: String,
        limit: u32,
    },
    Submit {
        model_key: String,
        embeddings: Vec<EmbeddingInput>,
    },
    Skip {
        model_key: String,
        job_id: String,
        reason: String,
    },
    PendingInsights {
        kind: InsightKind,
        version: u32,
        #[serde(default)]
        after: Option<i64>,
        limit: u32,
    },
    SubmitInsights {
        version: u32,
        results: Vec<InsightResult>,
    },
    InsightProgress {
        kind: InsightKind,
        version: u32,
    },
    RetryFailedInsights {
        kind: InsightKind,
    },
    Status,
    Prune,
    Search {
        model_key: String,
        vector: Vec<f32>,
        limit: u32,
    },
}
pub fn dispatch(request: Request) -> Result<Value> {
    let mut store = Store::open(Path::new(&request.root)).map_err(|message| {
        if message == UNSUPPORTED_CATALOG_VERSION {
            message
        } else {
            "Local catalog could not be opened".into()
        }
    })?;
    let value = execute(&mut store, request.command)?;
    // A worker-start failure must not misreport a durable metadata commit as failed.
    // Subsequent calls/startup retry. Job state remains durable in SQLite.
    let _worker = suwop_repository::analysis_store::wake(store.root());
    Ok(value)
}
fn execute(store: &mut Store, command: Command) -> Result<Value> {
    let value = match command {
        Command::SelectedInference => json(store.selected_inference()?)?,
        Command::SelectInference { dimensions } => json(store.select_inference(dimensions)?)?,
        Command::CompatibleInferenceStatuses => json(store.compatible_inference_statuses()?)?,
        Command::InferenceSpec { dimensions } => {
            json(crate::inference::specification(dimensions)?)?
        }
        Command::ConfigureInference { dimensions, budget } => {
            json(store.configure_inference(dimensions, budget)?)?
        }
        Command::SetInferenceBudget { model_key, budget } => {
            store.set_inference_budget(&model_key, budget)?;
            Value::Null
        }
        Command::InferenceStatus { model_key } => json(store.inference_status(&model_key)?)?,
        Command::FailInferenceJob {
            model_key,
            job_id,
            reason,
        } => Value::Bool(store.fail_inference_job(&model_key, &job_id, &reason)?),
        Command::SkipFailedInference {
            model_key,
            job_id,
            budget,
        } => json(store.skip_failed_inference(&model_key, &job_id, budget)?)?,
        Command::PauseInference { model_key, reason } => {
            store.pause_inference(&model_key, reason.as_deref())?;
            Value::Null
        }
        Command::AdmitInference {
            model_key,
            resident,
            available,
            loaded,
            pressure,
            query,
            preview,
        } => {
            let mode = if preview {
                InferenceAdmission::Preview
            } else if query {
                InferenceAdmission::Query
            } else {
                InferenceAdmission::Analysis
            };
            Value::Bool(
                store.admit_inference(&model_key, resident, available, loaded, pressure, mode)?,
            )
        }
        Command::ProjectEmbedding { vector, dimensions } => {
            json(crate::inference::project(&vector, dimensions)?)?
        }
        Command::QueryTokens { text } => json(crate::inference::query_tokens(&text)?)?,
        Command::ImageTokens { soft_tokens } => json(crate::inference::image_tokens(soft_tokens)?)?,
        Command::ValidateEmbeddingInput {
            expected,
            fresh,
            connection,
        } => {
            store.validate_embedding_input(&expected, &fresh, connection.as_ref())?;
            Value::Null
        }
        other => return execute_analysis(store, other),
    };
    Ok(value)
}

fn json(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

fn execute_analysis(store: &mut Store, command: Command) -> Result<Value> {
    let value = match command {
        Command::Register { model, budget } => Value::String(store.register(&model, &budget)?),
        Command::Rebuild { model_key, budget } => {
            store.rebuild(&model_key, &budget)?;
            Value::Null
        }
        Command::Pause { model_key } => {
            store.pause(&model_key, true)?;
            Value::Null
        }
        Command::Resume { model_key } => {
            store.pause(&model_key, false)?;
            Value::Null
        }
        Command::Pending { model_key, limit } => json(store.pending(&model_key, limit)?)?,
        Command::Submit {
            model_key,
            embeddings,
        } => {
            store.submit(&model_key, &embeddings)?;
            Value::Null
        }
        Command::Prune => json(store.prune()?)?,
        Command::Skip {
            model_key,
            job_id,
            reason,
        } => {
            store.skip(&model_key, &job_id, &reason)?;
            Value::Null
        }
        Command::PendingInsights {
            kind,
            version,
            after,
            limit,
        } => json(store.pending_insights(kind, version, after, limit)?)?,
        Command::SubmitInsights { version, results } => {
            json(store.submit_insights(version, results)?)?
        }
        Command::InsightProgress { kind, version } => json(store.insight_progress(kind, version)?)?,
        Command::RetryFailedInsights { kind } => json(store.retry_failed_insights(kind)?)?,
        Command::Status => json(store.status()?)?,
        Command::Search {
            model_key,
            vector,
            limit,
        } => json(store.search(&model_key, &vector, limit)?)?,
        _ => return Err("Unsupported analysis command".into()),
    };
    Ok(value)
}
