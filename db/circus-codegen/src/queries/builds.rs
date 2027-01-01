// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct CreateParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::JsonSql,
    T5: crate::JsonSql,
    T6: crate::StringSql,
    T7: crate::StringSql,
    T8: crate::StringSql,
    T9: crate::StringSql,
    T10: crate::StringSql,
    T11: crate::StringSql,
    T12: crate::ArraySql<Item = T11>,
    T13: crate::StringSql,
> {
    pub evaluation_id: uuid::Uuid,
    pub job_name: T1,
    pub drv_path: T2,
    pub system: Option<T3>,
    pub outputs: Option<T4>,
    pub is_aggregate: bool,
    pub constituents: Option<T5>,
    pub is_fod: bool,
    pub fod_hash: Option<T6>,
    pub meta_description: Option<T7>,
    pub meta_license: Option<T8>,
    pub meta_homepage: Option<T9>,
    pub meta_maintainers: Option<T10>,
    pub required_features: T12,
    pub kind: T13,
}
#[derive(Debug)]
pub struct AdoptDependencyParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::StringSql,
> {
    pub job_name: T1,
    pub meta_description: Option<T2>,
    pub meta_license: Option<T3>,
    pub meta_homepage: Option<T4>,
    pub meta_maintainers: Option<T5>,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ClaimUnnotifiedCreatedParams<T1: crate::StringSql> {
    pub dependency_prefix: T1,
    pub limit: i64,
}
#[derive(Debug)]
pub struct ListForJobsetEvaluationsParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub jobset_id: uuid::Uuid,
    pub evaluation_ids: T1,
}
#[derive(Debug)]
pub struct ListPendingParams<T1: crate::JsonSql> {
    pub venues: T1,
    pub unsupported_before: Option<jiff::Timestamp>,
    pub schedulable_capacity: i32,
    pub limit: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct StartParams {
    pub id: uuid::Uuid,
    pub agent_machine_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct QuarantineEffectParams<T1: crate::StringSql> {
    pub error_message: T1,
    pub id: uuid::Uuid,
    pub machine_id: uuid::Uuid,
    pub attempt: i32,
}
#[derive(Debug)]
pub struct CompleteParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
> {
    pub status: T1,
    pub log_path: Option<T2>,
    pub build_output_path: Option<T3>,
    pub error_message: Option<T4>,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct CompletePendingParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
> {
    pub status: T1,
    pub log_path: Option<T2>,
    pub build_output_path: Option<T3>,
    pub error_message: Option<T4>,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct CompleteDependencyFailedParams<T1: crate::StringSql> {
    pub error_message: Option<T1>,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ListPendingInSchedulerOrderParams<T1: crate::StringSql, T2: crate::StringSql> {
    pub system: Option<T1>,
    pub job_name: Option<T2>,
    pub limit: i64,
    pub offset: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct BumpPriorityParams {
    pub delta: i32,
    pub id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct ListForProjectParams {
    pub project_id: uuid::Uuid,
    pub limit: i64,
    pub offset: i64,
}
#[derive(Debug)]
pub struct ListRecentJobsForProjectParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub dependency_prefix: T1,
    pub include_hidden: bool,
    pub limit: i64,
}
#[derive(Debug)]
pub struct ProjectBuildSummaryParams<T1: crate::StringSql, T2: crate::ArraySql<Item = T1>> {
    pub failed_statuses: T2,
    pub project_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ResetOrphanedParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub older_than_secs: i64,
    pub excluded_ids: T1,
    pub reset_agent_builds: bool,
}
#[derive(Debug)]
pub struct ListFilteredParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
> {
    pub evaluation_id: Option<uuid::Uuid>,
    pub status: Option<T1>,
    pub system: Option<T2>,
    pub job_name: Option<T3>,
    pub kind: Option<T4>,
    pub limit: i64,
    pub offset: i64,
}
#[derive(Debug)]
pub struct CountFilteredParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
> {
    pub evaluation_id: Option<uuid::Uuid>,
    pub status: Option<T1>,
    pub system: Option<T2>,
    pub job_name: Option<T3>,
    pub kind: Option<T4>,
}
#[derive(Clone, Copy, Debug)]
pub struct SetClosureSizeParams {
    pub closure_size: i64,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct SetEffectiveFeaturesParams<T1: crate::StringSql, T2: crate::ArraySql<Item = T1>> {
    pub features: T2,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct SuccessfulBuildRootsParams<
    T1: crate::JsonSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::ArraySql<Item = T3>,
> {
    pub project_limits: T1,
    pub default_limit: i64,
    pub dependency_prefix: T2,
    pub rooted_paths: T4,
}
#[derive(Clone, Copy, Debug)]
pub struct SetKeepParams {
    pub keep: bool,
    pub id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct SetBuilderParams {
    pub builder_id: uuid::Uuid,
    pub id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct SetAgentParams {
    pub machine_id: uuid::Uuid,
    pub id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct AcknowledgeEffectStoppedParams {
    pub id: uuid::Uuid,
    pub machine_id: uuid::Uuid,
    pub attempt: i32,
}
#[derive(Debug)]
pub struct RecordAssignedEffectOutcomeParams<T1: crate::StringSql, T2: crate::StringSql> {
    pub status: T1,
    pub error_message: Option<T2>,
    pub id: uuid::Uuid,
    pub machine_id: uuid::Uuid,
    pub attempt: i32,
}
#[derive(Debug)]
pub struct FinalizeAssignedEffectAttemptParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
> {
    pub log_path: Option<T1>,
    pub build_output_path: Option<T2>,
    pub id: uuid::Uuid,
    pub status: T3,
    pub machine_id: uuid::Uuid,
    pub attempt: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct ReleaseTerminalEffectAttemptParams {
    pub id: uuid::Uuid,
    pub attempt: i32,
}
#[derive(Debug)]
pub struct ForceReleaseEffectParams<T1: crate::StringSql> {
    pub id: uuid::Uuid,
    pub outcome_unknown_error: T1,
}
#[derive(Debug)]
pub struct QuarantineOrphanedEffectsParams<
    T1: crate::StringSql,
    T2: crate::ArraySql<Item = uuid::Uuid>,
> {
    pub outcome_unknown_error: T1,
    pub active_build_ids: T2,
}
#[derive(Debug)]
pub struct DeleteUnreachedParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub kept: T1,
    pub evaluation_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct JobHistoryParams {
    pub id: uuid::Uuid,
    pub limit: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct ProjectHasRunningEffectParams {
    pub project_id: uuid::Uuid,
    pub evaluation_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ProjectHasActiveEffectAmongParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub active_build_ids: T1,
    pub project_id: uuid::Uuid,
    pub evaluation_id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq)]
pub struct BuildRow {
    pub id: uuid::Uuid,
    pub evaluation_id: uuid::Uuid,
    pub job_name: String,
    pub drv_path: String,
    pub status: String,
    pub started_at: Option<jiff::Timestamp>,
    pub completed_at: Option<jiff::Timestamp>,
    pub log_path: Option<String>,
    pub build_output_path: Option<String>,
    pub error_message: Option<String>,
    pub priority: i32,
    pub retry_count: i32,
    pub max_retries: i32,
    pub notification_pending_since: Option<jiff::Timestamp>,
    pub outputs: Option<serde_json::Value>,
    pub is_aggregate: bool,
    pub constituents: Option<serde_json::Value>,
    pub builder_id: Option<uuid::Uuid>,
    pub signed: bool,
    pub system: Option<String>,
    pub keep: bool,
    pub created_at: jiff::Timestamp,
    pub is_fod: bool,
    pub fod_hash: Option<String>,
    pub meta_description: Option<String>,
    pub meta_license: Option<String>,
    pub meta_homepage: Option<String>,
    pub meta_maintainers: Option<String>,
    pub required_features: Vec<String>,
    pub agent_machine_id: Option<uuid::Uuid>,
    pub started_notified_at: Option<jiff::Timestamp>,
    pub effective_features: Option<Vec<String>>,
    pub agent_losses: i32,
    pub closure_size: Option<i64>,
    pub kind: String,
    pub effect_execution_active: bool,
    pub attempt: i32,
    pub created_notified_at: Option<jiff::Timestamp>,
}
pub struct BuildRowBorrowed<'a> {
    pub id: uuid::Uuid,
    pub evaluation_id: uuid::Uuid,
    pub job_name: &'a str,
    pub drv_path: &'a str,
    pub status: &'a str,
    pub started_at: Option<jiff::Timestamp>,
    pub completed_at: Option<jiff::Timestamp>,
    pub log_path: Option<&'a str>,
    pub build_output_path: Option<&'a str>,
    pub error_message: Option<&'a str>,
    pub priority: i32,
    pub retry_count: i32,
    pub max_retries: i32,
    pub notification_pending_since: Option<jiff::Timestamp>,
    pub outputs: Option<postgres_types::Json<&'a serde_json::value::RawValue>>,
    pub is_aggregate: bool,
    pub constituents: Option<postgres_types::Json<&'a serde_json::value::RawValue>>,
    pub builder_id: Option<uuid::Uuid>,
    pub signed: bool,
    pub system: Option<&'a str>,
    pub keep: bool,
    pub created_at: jiff::Timestamp,
    pub is_fod: bool,
    pub fod_hash: Option<&'a str>,
    pub meta_description: Option<&'a str>,
    pub meta_license: Option<&'a str>,
    pub meta_homepage: Option<&'a str>,
    pub meta_maintainers: Option<&'a str>,
    pub required_features: crate::ArrayIterator<'a, &'a str>,
    pub agent_machine_id: Option<uuid::Uuid>,
    pub started_notified_at: Option<jiff::Timestamp>,
    pub effective_features: Option<crate::ArrayIterator<'a, &'a str>>,
    pub agent_losses: i32,
    pub closure_size: Option<i64>,
    pub kind: &'a str,
    pub effect_execution_active: bool,
    pub attempt: i32,
    pub created_notified_at: Option<jiff::Timestamp>,
}
impl<'a> From<BuildRowBorrowed<'a>> for BuildRow {
    fn from(
        BuildRowBorrowed {
            id,
            evaluation_id,
            job_name,
            drv_path,
            status,
            started_at,
            completed_at,
            log_path,
            build_output_path,
            error_message,
            priority,
            retry_count,
            max_retries,
            notification_pending_since,
            outputs,
            is_aggregate,
            constituents,
            builder_id,
            signed,
            system,
            keep,
            created_at,
            is_fod,
            fod_hash,
            meta_description,
            meta_license,
            meta_homepage,
            meta_maintainers,
            required_features,
            agent_machine_id,
            started_notified_at,
            effective_features,
            agent_losses,
            closure_size,
            kind,
            effect_execution_active,
            attempt,
            created_notified_at,
        }: BuildRowBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            evaluation_id,
            job_name: job_name.into(),
            drv_path: drv_path.into(),
            status: status.into(),
            started_at,
            completed_at,
            log_path: log_path.map(|v| v.into()),
            build_output_path: build_output_path.map(|v| v.into()),
            error_message: error_message.map(|v| v.into()),
            priority,
            retry_count,
            max_retries,
            notification_pending_since,
            outputs: outputs.map(|v| serde_json::from_str(v.0.get()).unwrap()),
            is_aggregate,
            constituents: constituents.map(|v| serde_json::from_str(v.0.get()).unwrap()),
            builder_id,
            signed,
            system: system.map(|v| v.into()),
            keep,
            created_at,
            is_fod,
            fod_hash: fod_hash.map(|v| v.into()),
            meta_description: meta_description.map(|v| v.into()),
            meta_license: meta_license.map(|v| v.into()),
            meta_homepage: meta_homepage.map(|v| v.into()),
            meta_maintainers: meta_maintainers.map(|v| v.into()),
            required_features: required_features.map(|v| v.into()).collect(),
            agent_machine_id,
            started_notified_at,
            effective_features: effective_features.map(|v| v.map(|v| v.into()).collect()),
            agent_losses,
            closure_size,
            kind: kind.into(),
            effect_execution_active,
            attempt,
            created_notified_at,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct PendingFeatureDemand {
    pub feature: String,
    pub builds: i64,
}
pub struct PendingFeatureDemandBorrowed<'a> {
    pub feature: &'a str,
    pub builds: i64,
}
impl<'a> From<PendingFeatureDemandBorrowed<'a>> for PendingFeatureDemand {
    fn from(
        PendingFeatureDemandBorrowed { feature, builds }: PendingFeatureDemandBorrowed<'a>,
    ) -> Self {
        Self {
            feature: feature.into(),
            builds,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectBuildSummary {
    pub failing: i64,
    pub queued: i64,
    pub systems: Vec<String>,
}
pub struct ProjectBuildSummaryBorrowed<'a> {
    pub failing: i64,
    pub queued: i64,
    pub systems: crate::ArrayIterator<'a, &'a str>,
}
impl<'a> From<ProjectBuildSummaryBorrowed<'a>> for ProjectBuildSummary {
    fn from(
        ProjectBuildSummaryBorrowed {
            failing,
            queued,
            systems,
        }: ProjectBuildSummaryBorrowed<'a>,
    ) -> Self {
        Self {
            failing,
            queued,
            systems: systems.map(|v| v.into()).collect(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetStats {
    pub total_builds: Option<i64>,
    pub completed_builds: Option<i64>,
    pub failed_builds: Option<i64>,
    pub running_builds: Option<i64>,
    pub pending_builds: Option<i64>,
    pub avg_duration_seconds: Option<f64>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct SuccessfulBuildRoots {
    pub path: String,
    pub root_target: Option<String>,
}
pub struct SuccessfulBuildRootsBorrowed<'a> {
    pub path: &'a str,
    pub root_target: Option<&'a str>,
}
impl<'a> From<SuccessfulBuildRootsBorrowed<'a>> for SuccessfulBuildRoots {
    fn from(
        SuccessfulBuildRootsBorrowed { path, root_target }: SuccessfulBuildRootsBorrowed<'a>,
    ) -> Self {
        Self {
            path: path.into(),
            root_target: root_target.map(|v| v.into()),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct BrokeIn {
    pub build_id: uuid::Uuid,
    pub commit_hash: String,
    pub commit_subject: Option<String>,
    pub last_success_build_id: uuid::Uuid,
    pub last_success_commit: String,
}
pub struct BrokeInBorrowed<'a> {
    pub build_id: uuid::Uuid,
    pub commit_hash: &'a str,
    pub commit_subject: Option<&'a str>,
    pub last_success_build_id: uuid::Uuid,
    pub last_success_commit: &'a str,
}
impl<'a> From<BrokeInBorrowed<'a>> for BrokeIn {
    fn from(
        BrokeInBorrowed {
            build_id,
            commit_hash,
            commit_subject,
            last_success_build_id,
            last_success_commit,
        }: BrokeInBorrowed<'a>,
    ) -> Self {
        Self {
            build_id,
            commit_hash: commit_hash.into(),
            commit_subject: commit_subject.map(|v| v.into()),
            last_success_build_id,
            last_success_commit: last_success_commit.into(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct JobHistory {
    pub build_id: uuid::Uuid,
    pub status: String,
    pub commit_hash: String,
    pub evaluation_time: jiff::Timestamp,
    pub started_at: Option<jiff::Timestamp>,
    pub completed_at: Option<jiff::Timestamp>,
    pub closure_size: Option<i64>,
}
pub struct JobHistoryBorrowed<'a> {
    pub build_id: uuid::Uuid,
    pub status: &'a str,
    pub commit_hash: &'a str,
    pub evaluation_time: jiff::Timestamp,
    pub started_at: Option<jiff::Timestamp>,
    pub completed_at: Option<jiff::Timestamp>,
    pub closure_size: Option<i64>,
}
impl<'a> From<JobHistoryBorrowed<'a>> for JobHistory {
    fn from(
        JobHistoryBorrowed {
            build_id,
            status,
            commit_hash,
            evaluation_time,
            started_at,
            completed_at,
            closure_size,
        }: JobHistoryBorrowed<'a>,
    ) -> Self {
        Self {
            build_id,
            status: status.into(),
            commit_hash: commit_hash.into(),
            evaluation_time,
            started_at,
            completed_at,
            closure_size,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct ExpectedDurations {
    pub build_id: uuid::Uuid,
    pub expected_secs: i64,
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct BuildRowQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<BuildRowBorrowed, tokio_postgres::Error>,
    mapper: fn(BuildRowBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BuildRowQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(BuildRowBorrowed) -> R) -> BuildRowQuery<'c, 'a, 's, C, R, N> {
        BuildRowQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct UuidUuidQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<uuid::Uuid, tokio_postgres::Error>,
    mapper: fn(uuid::Uuid) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> UuidUuidQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(uuid::Uuid) -> R) -> UuidUuidQuery<'c, 'a, 's, C, R, N> {
        UuidUuidQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct Optioni32Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<Option<i32>, tokio_postgres::Error>,
    mapper: fn(Option<i32>) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> Optioni32Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(Option<i32>) -> R) -> Optioni32Query<'c, 'a, 's, C, R, N> {
        Optioni32Query {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct BoolQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<bool, tokio_postgres::Error>,
    mapper: fn(bool) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BoolQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(bool) -> R) -> BoolQuery<'c, 'a, 's, C, R, N> {
        BoolQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct I32Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i32, tokio_postgres::Error>,
    mapper: fn(i32) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I32Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i32) -> R) -> I32Query<'c, 'a, 's, C, R, N> {
        I32Query {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct PendingFeatureDemandQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<PendingFeatureDemandBorrowed, tokio_postgres::Error>,
    mapper: fn(PendingFeatureDemandBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> PendingFeatureDemandQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(PendingFeatureDemandBorrowed) -> R,
    ) -> PendingFeatureDemandQuery<'c, 'a, 's, C, R, N> {
        PendingFeatureDemandQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct ProjectBuildSummaryQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ProjectBuildSummaryBorrowed, tokio_postgres::Error>,
    mapper: fn(ProjectBuildSummaryBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ProjectBuildSummaryQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ProjectBuildSummaryBorrowed) -> R,
    ) -> ProjectBuildSummaryQuery<'c, 'a, 's, C, R, N> {
        ProjectBuildSummaryQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct GetStatsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GetStats, tokio_postgres::Error>,
    mapper: fn(GetStats) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetStatsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(GetStats) -> R) -> GetStatsQuery<'c, 'a, 's, C, R, N> {
        GetStatsQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct I64Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i64, tokio_postgres::Error>,
    mapper: fn(i64) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I64Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i64) -> R) -> I64Query<'c, 'a, 's, C, R, N> {
        I64Query {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct SuccessfulBuildRootsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<SuccessfulBuildRootsBorrowed, tokio_postgres::Error>,
    mapper: fn(SuccessfulBuildRootsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> SuccessfulBuildRootsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(SuccessfulBuildRootsBorrowed) -> R,
    ) -> SuccessfulBuildRootsQuery<'c, 'a, 's, C, R, N> {
        SuccessfulBuildRootsQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct StringQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<&str, tokio_postgres::Error>,
    mapper: fn(&str) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> StringQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(&str) -> R) -> StringQuery<'c, 'a, 's, C, R, N> {
        StringQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct BrokeInQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<BrokeInBorrowed, tokio_postgres::Error>,
    mapper: fn(BrokeInBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BrokeInQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(BrokeInBorrowed) -> R) -> BrokeInQuery<'c, 'a, 's, C, R, N> {
        BrokeInQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct JobHistoryQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<JobHistoryBorrowed, tokio_postgres::Error>,
    mapper: fn(JobHistoryBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> JobHistoryQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(JobHistoryBorrowed) -> R,
    ) -> JobHistoryQuery<'c, 'a, 's, C, R, N> {
        JobHistoryQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct ExpectedDurationsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ExpectedDurations, tokio_postgres::Error>,
    mapper: fn(ExpectedDurations) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ExpectedDurationsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ExpectedDurations) -> R,
    ) -> ExpectedDurationsQuery<'c, 'a, 's, C, R, N> {
        ExpectedDurationsQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct CreateStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create() -> CreateStmt {
    CreateStmt(
        "INSERT INTO builds ( evaluation_id, job_name, drv_path, status, system, outputs, is_aggregate, constituents, is_fod, fod_hash, meta_description, meta_license, meta_homepage, meta_maintainers, required_features, kind ) VALUES ( $1, $2, $3, 'pending', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15 ) RETURNING *",
        None,
    )
}
impl CreateStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::JsonSql,
        T5: crate::JsonSql,
        T6: crate::StringSql,
        T7: crate::StringSql,
        T8: crate::StringSql,
        T9: crate::StringSql,
        T10: crate::StringSql,
        T11: crate::StringSql,
        T12: crate::ArraySql<Item = T11>,
        T13: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        evaluation_id: &'a uuid::Uuid,
        job_name: &'a T1,
        drv_path: &'a T2,
        system: &'a Option<T3>,
        outputs: &'a Option<T4>,
        is_aggregate: &'a bool,
        constituents: &'a Option<T5>,
        is_fod: &'a bool,
        fod_hash: &'a Option<T6>,
        meta_description: &'a Option<T7>,
        meta_license: &'a Option<T8>,
        meta_homepage: &'a Option<T9>,
        meta_maintainers: &'a Option<T10>,
        required_features: &'a T12,
        kind: &'a T13,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 15> {
        BuildRowQuery {
            client,
            params: [
                evaluation_id,
                job_name,
                drv_path,
                system,
                outputs,
                is_aggregate,
                constituents,
                is_fod,
                fod_hash,
                meta_description,
                meta_license,
                meta_homepage,
                meta_maintainers,
                required_features,
                kind,
            ],
            typed_params: Some([
                (evaluation_id, postgres_types::Type::UUID),
                (job_name, postgres_types::Type::VARCHAR),
                (drv_path, postgres_types::Type::TEXT),
                (system, postgres_types::Type::VARCHAR),
                (outputs, postgres_types::Type::JSONB),
                (is_aggregate, postgres_types::Type::BOOL),
                (constituents, postgres_types::Type::JSONB),
                (is_fod, postgres_types::Type::BOOL),
                (fod_hash, postgres_types::Type::TEXT),
                (meta_description, postgres_types::Type::TEXT),
                (meta_license, postgres_types::Type::TEXT),
                (meta_homepage, postgres_types::Type::TEXT),
                (meta_maintainers, postgres_types::Type::TEXT),
                (required_features, postgres_types::Type::TEXT_ARRAY),
                (kind, postgres_types::Type::TEXT),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::JsonSql,
    T5: crate::JsonSql,
    T6: crate::StringSql,
    T7: crate::StringSql,
    T8: crate::StringSql,
    T9: crate::StringSql,
    T10: crate::StringSql,
    T11: crate::StringSql,
    T12: crate::ArraySql<Item = T11>,
    T13: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CreateParams<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 15>,
        C,
    > for CreateStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CreateParams<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 15> {
        self.bind(
            client,
            &params.evaluation_id,
            &params.job_name,
            &params.drv_path,
            &params.system,
            &params.outputs,
            &params.is_aggregate,
            &params.constituents,
            &params.is_fod,
            &params.fod_hash,
            &params.meta_description,
            &params.meta_license,
            &params.meta_homepage,
            &params.meta_maintainers,
            &params.required_features,
            &params.kind,
        )
    }
}
pub struct AdoptDependencyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn adopt_dependency() -> AdoptDependencyStmt {
    AdoptDependencyStmt(
        "UPDATE builds SET job_name = $1, meta_description = $2, meta_license = $3, meta_homepage = $4, meta_maintainers = $5, created_notified_at = NULL WHERE id = $6 RETURNING *",
        None,
    )
}
impl AdoptDependencyStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::StringSql,
        T5: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        job_name: &'a T1,
        meta_description: &'a Option<T2>,
        meta_license: &'a Option<T3>,
        meta_homepage: &'a Option<T4>,
        meta_maintainers: &'a Option<T5>,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 6> {
        BuildRowQuery {
            client,
            params: [
                job_name,
                meta_description,
                meta_license,
                meta_homepage,
                meta_maintainers,
                id,
            ],
            typed_params: Some([
                (job_name, postgres_types::Type::VARCHAR),
                (meta_description, postgres_types::Type::TEXT),
                (meta_license, postgres_types::Type::TEXT),
                (meta_homepage, postgres_types::Type::TEXT),
                (meta_maintainers, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        AdoptDependencyParams<T1, T2, T3, T4, T5>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 6>,
        C,
    > for AdoptDependencyStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a AdoptDependencyParams<T1, T2, T3, T4, T5>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 6> {
        self.bind(
            client,
            &params.job_name,
            &params.meta_description,
            &params.meta_license,
            &params.meta_homepage,
            &params.meta_maintainers,
            &params.id,
        )
    }
}
pub struct ClaimUnnotifiedCreatedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn claim_unnotified_created() -> ClaimUnnotifiedCreatedStmt {
    ClaimUnnotifiedCreatedStmt(
        "WITH claimed AS ( SELECT id FROM builds WHERE created_notified_at IS NULL AND NOT is_aggregate AND NOT starts_with(job_name, $1) ORDER BY created_at ASC, id ASC LIMIT $2 FOR UPDATE SKIP LOCKED ) UPDATE builds SET created_notified_at = NOW() FROM claimed WHERE builds.id = claimed.id RETURNING builds.*",
        None,
    )
}
impl ClaimUnnotifiedCreatedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        dependency_prefix: &'a T1,
        limit: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [dependency_prefix, limit],
            typed_params: Some([
                (dependency_prefix, postgres_types::Type::TEXT),
                (limit, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ClaimUnnotifiedCreatedParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for ClaimUnnotifiedCreatedStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ClaimUnnotifiedCreatedParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.dependency_prefix, &params.limit)
    }
}
pub struct GetCompletedByDrvPathStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_completed_by_drv_path() -> GetCompletedByDrvPathStmt {
    GetCompletedByDrvPathStmt(
        "SELECT * FROM builds WHERE drv_path = $1 AND status = 'succeeded' AND kind = 'build' LIMIT 1",
        None,
    )
}
impl GetCompletedByDrvPathStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        drv_path: &'a T1,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [drv_path],
            typed_params: Some([(drv_path, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct GetStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get() -> GetStmt {
    GetStmt("SELECT * FROM builds WHERE id = $1", None)
}
impl GetStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct ProjectIdForBuildStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn project_id_for_build() -> ProjectIdForBuildStmt {
    ProjectIdForBuildStmt(
        "SELECT j.project_id FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = $1",
        None,
    )
}
impl ProjectIdForBuildStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct JobsetBuildTimeoutForBuildStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn jobset_build_timeout_for_build() -> JobsetBuildTimeoutForBuildStmt {
    JobsetBuildTimeoutForBuildStmt(
        "SELECT j.build_timeout FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = $1",
        None,
    )
}
impl JobsetBuildTimeoutForBuildStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> Optioni32Query<'c, 'a, 's, C, Option<i32>, 1> {
        Optioni32Query {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListForEvaluationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_for_evaluation() -> ListForEvaluationStmt {
    ListForEvaluationStmt(
        "SELECT * FROM builds WHERE evaluation_id = $1 ORDER BY created_at DESC",
        None,
    )
}
impl ListForEvaluationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        evaluation_id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [evaluation_id],
            typed_params: Some([(evaluation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct HasActiveForEvaluationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn has_active_for_evaluation() -> HasActiveForEvaluationStmt {
    HasActiveForEvaluationStmt(
        "SELECT EXISTS ( SELECT 1 FROM builds WHERE evaluation_id = $1 AND status IN ('pending', 'running') )",
        None,
    )
}
impl HasActiveForEvaluationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        evaluation_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [evaluation_id],
            typed_params: Some([(evaluation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListForJobsetEvaluationsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_for_jobset_evaluations() -> ListForJobsetEvaluationsStmt {
    ListForJobsetEvaluationsStmt(
        "SELECT b.* FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE e.jobset_id = $1 AND b.evaluation_id = ANY($2) ORDER BY b.job_name ASC, e.evaluation_time DESC",
        None,
    )
}
impl ListForJobsetEvaluationsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        jobset_id: &'a uuid::Uuid,
        evaluation_ids: &'a T1,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [jobset_id, evaluation_ids],
            typed_params: Some([
                (jobset_id, postgres_types::Type::UUID),
                (evaluation_ids, postgres_types::Type::UUID_ARRAY),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListForJobsetEvaluationsParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for ListForJobsetEvaluationsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListForJobsetEvaluationsParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.jobset_id, &params.evaluation_ids)
    }
}
pub struct ListPendingStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_pending() -> ListPendingStmt {
    ListPendingStmt(
        "WITH venues AS MATERIALIZED ( SELECT * FROM jsonb_to_recordset($1::jsonb) AS v( systems text[], supported_features text[], mandatory_features text[], runs_systemless bool ) ), eligible_pending AS ( SELECT b.* FROM builds b WHERE b.status = 'pending' AND ( b.is_aggregate OR b.created_at < $2::timestamptz OR EXISTS ( SELECT 1 FROM venues v WHERE ( b.system = 'builtin' OR b.system = ANY(v.systems) OR (b.system IS NULL AND v.runs_systemless) ) AND COALESCE(b.effective_features, b.required_features) <@ v.supported_features AND v.mandatory_features <@ COALESCE(b.effective_features, b.required_features) ) ) AND NOT EXISTS ( SELECT 1 FROM build_dependencies bd JOIN builds dep ON dep.id = bd.dependency_build_id WHERE bd.build_id = b.id AND dep.status != 'succeeded' ) AND NOT EXISTS ( SELECT 1 FROM builds active WHERE active.drv_path = b.drv_path AND active.status = 'running' ) ), running_counts AS ( SELECT e.jobset_id, COUNT(*) AS running FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE b.status = 'running' GROUP BY e.jobset_id ), active_shares AS ( SELECT j.id AS jobset_id, j.scheduling_shares, COALESCE(rc.running, 0) AS running, SUM(j.scheduling_shares) OVER () AS total_shares FROM jobsets j JOIN evaluations e2 ON e2.jobset_id = j.id JOIN eligible_pending b2 ON b2.evaluation_id = e2.id LEFT JOIN running_counts rc ON rc.jobset_id = j.id WHERE j.scheduling_shares > 0 GROUP BY j.id, j.scheduling_shares, rc.running ) SELECT b.* FROM eligible_pending b JOIN evaluations e ON b.evaluation_id = e.id JOIN active_shares ash ON ash.jobset_id = e.jobset_id ORDER BY b.priority DESC, cardinality(COALESCE(b.effective_features, b.required_features)) DESC, (ash.scheduling_shares::float / GREATEST(ash.total_shares, 1) - ash.running::float / GREATEST($3, 1)) DESC, b.created_at ASC, b.id ASC LIMIT $4",
        None,
    )
}
impl ListPendingStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql>(
        &'s self,
        client: &'c C,
        venues: &'a T1,
        unsupported_before: &'a Option<jiff::Timestamp>,
        schedulable_capacity: &'a i32,
        limit: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        BuildRowQuery {
            client,
            params: [venues, unsupported_before, schedulable_capacity, limit],
            typed_params: Some([
                (venues, postgres_types::Type::JSONB),
                (unsupported_before, postgres_types::Type::TIMESTAMPTZ),
                (schedulable_capacity, postgres_types::Type::INT4),
                (limit, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListPendingParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 4>,
        C,
    > for ListPendingStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListPendingParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        self.bind(
            client,
            &params.venues,
            &params.unsupported_before,
            &params.schedulable_capacity,
            &params.limit,
        )
    }
}
pub struct StartStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn start() -> StartStmt {
    StartStmt(
        "WITH candidate AS ( SELECT b.id FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = $1 AND b.status = 'pending' AND pg_try_advisory_xact_lock(hashtextextended(b.drv_path, 0)) AND NOT EXISTS ( SELECT 1 FROM builds active WHERE active.drv_path = b.drv_path AND active.status = 'running' ) AND CASE WHEN b.kind = 'effect' THEN pg_try_advisory_xact_lock( hashtextextended('circus-effect-project:' || j.project_id::text, 0) ) AND NOT EXISTS ( SELECT 1 FROM builds active JOIN evaluations active_e ON active_e.id = active.evaluation_id JOIN jobsets active_j ON active_j.id = active_e.jobset_id WHERE active_j.project_id = j.project_id AND active.kind = 'effect' AND ( active.status = 'running' OR ( active.status = 'cancelled' AND active.effect_execution_active ) ) AND active.evaluation_id != b.evaluation_id ) ELSE true END FOR UPDATE SKIP LOCKED ) UPDATE builds SET status = 'running', started_at = NOW(), agent_machine_id = COALESCE( NULLIF($2::uuid, '00000000-0000-0000-0000-000000000000'), builds.agent_machine_id ), effect_execution_active = ( builds.kind = 'effect' AND NULLIF( $2::uuid, '00000000-0000-0000-0000-000000000000' ) IS NOT NULL ) FROM candidate WHERE builds.id = candidate.id RETURNING builds.*",
        None,
    )
}
impl StartStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        agent_machine_id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [id, agent_machine_id],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (agent_machine_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        StartParams,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for StartStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a StartParams,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.id, &params.agent_machine_id)
    }
}
pub struct MarkStartedNotifiedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_started_notified() -> MarkStartedNotifiedStmt {
    MarkStartedNotifiedStmt(
        "UPDATE builds SET started_notified_at = NOW(), created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $1 AND started_notified_at IS NULL RETURNING id",
        None,
    )
}
impl MarkStartedNotifiedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct RequeueStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn requeue() -> RequeueStmt {
    RequeueStmt(
        "WITH bumped AS ( UPDATE builds SET status = 'pending', started_at = NULL, completed_at = NULL, effective_features = NULL, agent_machine_id = NULL, effect_execution_active = FALSE WHERE id = $1 AND status = 'running' RETURNING * ) SELECT * FROM bumped",
        None,
    )
}
impl RequeueStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct RecordAgentLossStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_agent_loss() -> RecordAgentLossStmt {
    RecordAgentLossStmt(
        "UPDATE builds SET agent_losses = agent_losses + 1 WHERE id = $1 AND status = 'running' RETURNING agent_losses",
        None,
    )
}
impl RecordAgentLossStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> I32Query<'c, 'a, 's, C, i32, 1> {
        I32Query {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct QuarantineEffectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn quarantine_effect() -> QuarantineEffectStmt {
    QuarantineEffectStmt(
        "UPDATE builds SET status = 'running', completed_at = NULL, error_message = $1, effect_execution_active = TRUE WHERE id = $2 AND kind = 'effect' AND status IN ('running', 'cancelled') AND effect_execution_active AND agent_machine_id = $3 AND retry_count = $4 RETURNING id",
        None,
    )
}
impl QuarantineEffectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        error_message: &'a T1,
        id: &'a uuid::Uuid,
        machine_id: &'a uuid::Uuid,
        attempt: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4> {
        UuidUuidQuery {
            client,
            params: [error_message, id, machine_id, attempt],
            typed_params: Some([
                (error_message, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
                (machine_id, postgres_types::Type::UUID),
                (attempt, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        QuarantineEffectParams<T1>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4>,
        C,
    > for QuarantineEffectStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a QuarantineEffectParams<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4> {
        self.bind(
            client,
            &params.error_message,
            &params.id,
            &params.machine_id,
            &params.attempt,
        )
    }
}
pub struct RetryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn retry() -> RetryStmt {
    RetryStmt(
        "UPDATE builds SET status = 'pending', started_at = NULL, retry_count = retry_count + 1, completed_at = NULL, effective_features = NULL WHERE id = $1 AND status = 'running' AND kind = 'build'",
        None,
    )
}
impl RetryStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct CompleteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn complete() -> CompleteStmt {
    CompleteStmt(
        "UPDATE builds SET status = $1, completed_at = NOW(), log_path = $2, build_output_path = $3, error_message = $4, created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $5 AND status IN ('pending', 'running') AND kind = 'build' RETURNING *",
        None,
    )
}
impl CompleteStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        status: &'a T1,
        log_path: &'a Option<T2>,
        build_output_path: &'a Option<T3>,
        error_message: &'a Option<T4>,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 5> {
        BuildRowQuery {
            client,
            params: [status, log_path, build_output_path, error_message, id],
            typed_params: Some([
                (status, postgres_types::Type::TEXT),
                (log_path, postgres_types::Type::TEXT),
                (build_output_path, postgres_types::Type::TEXT),
                (error_message, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CompleteParams<T1, T2, T3, T4>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 5>,
        C,
    > for CompleteStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CompleteParams<T1, T2, T3, T4>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 5> {
        self.bind(
            client,
            &params.status,
            &params.log_path,
            &params.build_output_path,
            &params.error_message,
            &params.id,
        )
    }
}
pub struct CompletePendingStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn complete_pending() -> CompletePendingStmt {
    CompletePendingStmt(
        "UPDATE builds SET status = $1, completed_at = NOW(), log_path = $2, build_output_path = $3, error_message = $4, created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $5 AND status = 'pending' RETURNING *",
        None,
    )
}
impl CompletePendingStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        status: &'a T1,
        log_path: &'a Option<T2>,
        build_output_path: &'a Option<T3>,
        error_message: &'a Option<T4>,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 5> {
        BuildRowQuery {
            client,
            params: [status, log_path, build_output_path, error_message, id],
            typed_params: Some([
                (status, postgres_types::Type::TEXT),
                (log_path, postgres_types::Type::TEXT),
                (build_output_path, postgres_types::Type::TEXT),
                (error_message, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CompletePendingParams<T1, T2, T3, T4>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 5>,
        C,
    > for CompletePendingStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CompletePendingParams<T1, T2, T3, T4>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 5> {
        self.bind(
            client,
            &params.status,
            &params.log_path,
            &params.build_output_path,
            &params.error_message,
            &params.id,
        )
    }
}
pub struct CompleteDependencyFailedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn complete_dependency_failed() -> CompleteDependencyFailedStmt {
    CompleteDependencyFailedStmt(
        "UPDATE builds SET status = 'dependency_failed', completed_at = NOW(), error_message = $1, created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $2 AND status = 'pending' AND EXISTS ( SELECT 1 FROM build_dependencies bd JOIN builds dep ON dep.id = bd.dependency_build_id WHERE bd.build_id = builds.id AND dep.status NOT IN ('pending', 'running', 'succeeded') ) RETURNING *",
        None,
    )
}
impl CompleteDependencyFailedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        error_message: &'a Option<T1>,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [error_message, id],
            typed_params: Some([
                (error_message, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CompleteDependencyFailedParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for CompleteDependencyFailedStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CompleteDependencyFailedParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.error_message, &params.id)
    }
}
pub struct ListPendingInSchedulerOrderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_pending_in_scheduler_order() -> ListPendingInSchedulerOrderStmt {
    ListPendingInSchedulerOrderStmt(
        "SELECT * FROM builds WHERE status = 'pending' AND kind = 'build' AND ($1::text IS NULL OR system = $1) AND ($2::text IS NULL OR job_name ILIKE '%' || $2 || '%') ORDER BY priority DESC, cardinality(COALESCE(effective_features, required_features)) DESC, created_at ASC, id ASC LIMIT $3 OFFSET $4",
        None,
    )
}
impl ListPendingInSchedulerOrderStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql>(
        &'s self,
        client: &'c C,
        system: &'a Option<T1>,
        job_name: &'a Option<T2>,
        limit: &'a i64,
        offset: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        BuildRowQuery {
            client,
            params: [system, job_name, limit, offset],
            typed_params: Some([
                (system, postgres_types::Type::TEXT),
                (job_name, postgres_types::Type::TEXT),
                (limit, postgres_types::Type::INT8),
                (offset, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListPendingInSchedulerOrderParams<T1, T2>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 4>,
        C,
    > for ListPendingInSchedulerOrderStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListPendingInSchedulerOrderParams<T1, T2>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        self.bind(
            client,
            &params.system,
            &params.job_name,
            &params.limit,
            &params.offset,
        )
    }
}
pub struct ListPendingForSystemsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_pending_for_systems() -> ListPendingForSystemsStmt {
    ListPendingForSystemsStmt(
        "SELECT * FROM builds WHERE status = 'pending' AND kind = 'build' AND system = ANY($1) ORDER BY priority DESC, created_at ASC LIMIT 512",
        None,
    )
}
impl ListPendingForSystemsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::ArraySql<Item = T1>,
    >(
        &'s self,
        client: &'c C,
        systems: &'a T2,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [systems],
            typed_params: Some([(systems, postgres_types::Type::TEXT_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct PendingFeatureDemandStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn pending_feature_demand() -> PendingFeatureDemandStmt {
    PendingFeatureDemandStmt(
        "SELECT feature, COUNT(*) AS builds FROM builds, unnest(COALESCE(effective_features, required_features)) AS feature WHERE status = 'pending' AND system = $1 GROUP BY feature",
        None,
    )
}
impl PendingFeatureDemandStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        system: &'a T1,
    ) -> PendingFeatureDemandQuery<'c, 'a, 's, C, PendingFeatureDemand, 1> {
        PendingFeatureDemandQuery {
            client,
            params: [system],
            typed_params: Some([(system, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<PendingFeatureDemandBorrowed, tokio_postgres::Error> {
                Ok(PendingFeatureDemandBorrowed {
                    feature: row.try_get(0)?,
                    builds: row.try_get(1)?,
                })
            },
            mapper: |it| PendingFeatureDemand::from(it),
        }
    }
}
pub struct BumpPriorityStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn bump_priority() -> BumpPriorityStmt {
    BumpPriorityStmt(
        "UPDATE builds SET priority = priority + $1 WHERE id = $2 AND status = 'pending' RETURNING *",
        None,
    )
}
impl BumpPriorityStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        delta: &'a i32,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [delta, id],
            typed_params: Some([
                (delta, postgres_types::Type::INT4),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        BumpPriorityParams,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for BumpPriorityStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a BumpPriorityParams,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.delta, &params.id)
    }
}
pub struct ListRecentStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_recent() -> ListRecentStmt {
    ListRecentStmt(
        "SELECT * FROM builds ORDER BY created_at DESC LIMIT $1",
        None,
    )
}
impl ListRecentStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        limit: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [limit],
            typed_params: Some([(limit, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct ListForProjectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_for_project() -> ListForProjectStmt {
    ListForProjectStmt(
        "SELECT b.* FROM builds b JOIN evaluations e ON b.evaluation_id = e.id JOIN jobsets j ON e.jobset_id = j.id WHERE j.project_id = $1 ORDER BY b.created_at DESC LIMIT $2 OFFSET $3",
        None,
    )
}
impl ListForProjectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        limit: &'a i64,
        offset: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 3> {
        BuildRowQuery {
            client,
            params: [project_id, limit, offset],
            typed_params: Some([
                (project_id, postgres_types::Type::UUID),
                (limit, postgres_types::Type::INT8),
                (offset, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListForProjectParams,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 3>,
        C,
    > for ListForProjectStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListForProjectParams,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 3> {
        self.bind(client, &params.project_id, &params.limit, &params.offset)
    }
}
pub struct ListRecentJobsForProjectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_recent_jobs_for_project() -> ListRecentJobsForProjectStmt {
    ListRecentJobsForProjectStmt(
        "SELECT b.* FROM builds b JOIN evaluations e ON b.evaluation_id = e.id JOIN jobsets j ON e.jobset_id = j.id WHERE j.project_id = $1 AND NOT starts_with(b.job_name, $2) AND ($3::boolean OR e.hidden = false) ORDER BY b.created_at DESC LIMIT $4",
        None,
    )
}
impl ListRecentJobsForProjectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        dependency_prefix: &'a T1,
        include_hidden: &'a bool,
        limit: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        BuildRowQuery {
            client,
            params: [project_id, dependency_prefix, include_hidden, limit],
            typed_params: Some([
                (project_id, postgres_types::Type::UUID),
                (dependency_prefix, postgres_types::Type::TEXT),
                (include_hidden, postgres_types::Type::BOOL),
                (limit, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListRecentJobsForProjectParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 4>,
        C,
    > for ListRecentJobsForProjectStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListRecentJobsForProjectParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 4> {
        self.bind(
            client,
            &params.project_id,
            &params.dependency_prefix,
            &params.include_hidden,
            &params.limit,
        )
    }
}
pub struct ProjectBuildSummaryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn project_build_summary() -> ProjectBuildSummaryStmt {
    ProjectBuildSummaryStmt(
        "SELECT COUNT(*) FILTER (WHERE b.status = ANY($1))::bigint AS failing, COUNT(*) FILTER (WHERE b.status = 'pending')::bigint AS queued, COALESCE( ARRAY_AGG(DISTINCT b.system ORDER BY b.system) FILTER (WHERE b.system IS NOT NULL), '{}' )::text[] AS systems FROM builds b JOIN evaluations e ON b.evaluation_id = e.id JOIN jobsets j ON e.jobset_id = j.id WHERE j.project_id = $2 AND b.kind = 'build'",
        None,
    )
}
impl ProjectBuildSummaryStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::ArraySql<Item = T1>,
    >(
        &'s self,
        client: &'c C,
        failed_statuses: &'a T2,
        project_id: &'a uuid::Uuid,
    ) -> ProjectBuildSummaryQuery<'c, 'a, 's, C, ProjectBuildSummary, 2> {
        ProjectBuildSummaryQuery {
            client,
            params: [failed_statuses, project_id],
            typed_params: Some([
                (failed_statuses, postgres_types::Type::TEXT_ARRAY),
                (project_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ProjectBuildSummaryBorrowed, tokio_postgres::Error> {
                Ok(ProjectBuildSummaryBorrowed {
                    failing: row.try_get(0)?,
                    queued: row.try_get(1)?,
                    systems: row.try_get(2)?,
                })
            },
            mapper: |it| ProjectBuildSummary::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::ArraySql<Item = T1>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ProjectBuildSummaryParams<T1, T2>,
        ProjectBuildSummaryQuery<'c, 'a, 's, C, ProjectBuildSummary, 2>,
        C,
    > for ProjectBuildSummaryStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ProjectBuildSummaryParams<T1, T2>,
    ) -> ProjectBuildSummaryQuery<'c, 'a, 's, C, ProjectBuildSummary, 2> {
        self.bind(client, &params.failed_statuses, &params.project_id)
    }
}
pub struct GetStatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_stats() -> GetStatsStmt {
    GetStatsStmt("SELECT * FROM build_stats", None)
}
impl GetStatsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> GetStatsQuery<'c, 'a, 's, C, GetStats, 0> {
        GetStatsQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<GetStats, tokio_postgres::Error> {
                Ok(GetStats {
                    total_builds: row.try_get(0)?,
                    completed_builds: row.try_get(1)?,
                    failed_builds: row.try_get(2)?,
                    running_builds: row.try_get(3)?,
                    pending_builds: row.try_get(4)?,
                    avg_duration_seconds: row.try_get(5)?,
                })
            },
            mapper: |it| GetStats::from(it),
        }
    }
}
pub struct ResetOrphanedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn reset_orphaned() -> ResetOrphanedStmt {
    ResetOrphanedStmt(
        "UPDATE builds SET status = 'pending', started_at = NULL, effective_features = NULL WHERE status = 'running' AND kind != 'effect' AND started_at < NOW() - make_interval(secs => $1::bigint) AND NOT (id = ANY($2)) AND (agent_machine_id IS NULL OR $3::bool)",
        None,
    )
}
impl ResetOrphanedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        older_than_secs: &'a i64,
        excluded_ids: &'a T1,
        reset_agent_builds: &'a bool,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (older_than_secs, postgres_types::Type::INT8),
                (excluded_ids, postgres_types::Type::UUID_ARRAY),
                (reset_agent_builds, postgres_types::Type::BOOL),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[older_than_secs, excluded_ids, reset_agent_builds],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        ResetOrphanedParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for ResetOrphanedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a ResetOrphanedParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.older_than_secs,
            &params.excluded_ids,
            &params.reset_agent_builds,
        ))
    }
}
pub struct ListRunningOnAgentStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_running_on_agent() -> ListRunningOnAgentStmt {
    ListRunningOnAgentStmt(
        "SELECT id FROM builds WHERE id = ANY($1) AND status = 'running' AND agent_machine_id IS NOT NULL",
        None,
    )
}
impl ListRunningOnAgentStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        ids: &'a T1,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [ids],
            typed_params: Some([(ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListPendingWithFailedDepsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_pending_with_failed_deps() -> ListPendingWithFailedDepsStmt {
    ListPendingWithFailedDepsStmt(
        "SELECT DISTINCT b.* FROM builds b JOIN build_dependencies bd ON bd.build_id = b.id JOIN builds dep ON dep.id = bd.dependency_build_id WHERE b.status = 'pending' AND dep.status NOT IN ('pending', 'running', 'succeeded')",
        None,
    )
}
impl ListPendingWithFailedDepsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 0> {
        BuildRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct ListFilteredStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_filtered() -> ListFilteredStmt {
    ListFilteredStmt(
        "SELECT * FROM builds WHERE ($1::uuid IS NULL OR evaluation_id = $1) AND ($2::text IS NULL OR status = $2) AND ($3::text IS NULL OR system = $3) AND ($4::text IS NULL OR job_name ILIKE '%' || $4 || '%') AND ($5::text IS NULL OR kind = $5) ORDER BY created_at DESC LIMIT $6 OFFSET $7",
        None,
    )
}
impl ListFilteredStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        evaluation_id: &'a Option<uuid::Uuid>,
        status: &'a Option<T1>,
        system: &'a Option<T2>,
        job_name: &'a Option<T3>,
        kind: &'a Option<T4>,
        limit: &'a i64,
        offset: &'a i64,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 7> {
        BuildRowQuery {
            client,
            params: [evaluation_id, status, system, job_name, kind, limit, offset],
            typed_params: Some([
                (evaluation_id, postgres_types::Type::UUID),
                (status, postgres_types::Type::TEXT),
                (system, postgres_types::Type::TEXT),
                (job_name, postgres_types::Type::TEXT),
                (kind, postgres_types::Type::TEXT),
                (limit, postgres_types::Type::INT8),
                (offset, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListFilteredParams<T1, T2, T3, T4>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 7>,
        C,
    > for ListFilteredStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListFilteredParams<T1, T2, T3, T4>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 7> {
        self.bind(
            client,
            &params.evaluation_id,
            &params.status,
            &params.system,
            &params.job_name,
            &params.kind,
            &params.limit,
            &params.offset,
        )
    }
}
pub struct CountFilteredStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count_filtered() -> CountFilteredStmt {
    CountFilteredStmt(
        "SELECT COUNT(*) FROM builds WHERE ($1::uuid IS NULL OR evaluation_id = $1) AND ($2::text IS NULL OR status = $2) AND ($3::text IS NULL OR system = $3) AND ($4::text IS NULL OR job_name ILIKE '%' || $4 || '%') AND ($5::text IS NULL OR kind = $5)",
        None,
    )
}
impl CountFilteredStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        evaluation_id: &'a Option<uuid::Uuid>,
        status: &'a Option<T1>,
        system: &'a Option<T2>,
        job_name: &'a Option<T3>,
        kind: &'a Option<T4>,
    ) -> I64Query<'c, 'a, 's, C, i64, 5> {
        I64Query {
            client,
            params: [evaluation_id, status, system, job_name, kind],
            typed_params: Some([
                (evaluation_id, postgres_types::Type::UUID),
                (status, postgres_types::Type::TEXT),
                (system, postgres_types::Type::TEXT),
                (job_name, postgres_types::Type::TEXT),
                (kind, postgres_types::Type::TEXT),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CountFilteredParams<T1, T2, T3, T4>,
        I64Query<'c, 'a, 's, C, i64, 5>,
        C,
    > for CountFilteredStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CountFilteredParams<T1, T2, T3, T4>,
    ) -> I64Query<'c, 'a, 's, C, i64, 5> {
        self.bind(
            client,
            &params.evaluation_id,
            &params.status,
            &params.system,
            &params.job_name,
            &params.kind,
        )
    }
}
pub struct GetCancelledAmongStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_cancelled_among() -> GetCancelledAmongStmt {
    GetCancelledAmongStmt(
        "SELECT requested.id FROM unnest($1::uuid[]) AS requested (id) WHERE NOT EXISTS ( SELECT 1 FROM builds b WHERE b.id = requested.id AND b.status <> 'cancelled' )",
        None,
    )
}
impl GetCancelledAmongStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        build_ids: &'a T1,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [build_ids],
            typed_params: Some([(build_ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct CancelStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn cancel() -> CancelStmt {
    CancelStmt(
        "UPDATE builds SET status = 'cancelled', completed_at = NOW(), created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $1 AND status IN ('pending', 'running') RETURNING *",
        None,
    )
}
impl CancelStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct CancelCascadeDependentsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn cancel_cascade_dependents() -> CancelCascadeDependentsStmt {
    CancelCascadeDependentsStmt(
        "SELECT build_id FROM build_dependencies WHERE dependency_build_id = $1",
        None,
    )
}
impl CancelCascadeDependentsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        dependency_build_id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [dependency_build_id],
            typed_params: Some([(dependency_build_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct RestartStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn restart() -> RestartStmt {
    RestartStmt(
        "UPDATE builds SET status = 'pending', started_at = NULL, completed_at = NULL, log_path = NULL, build_output_path = NULL, error_message = NULL, started_notified_at = NULL, effective_features = NULL, retry_count = CASE WHEN kind = 'effect' THEN retry_count + 1 ELSE 0 END, agent_losses = 0, agent_machine_id = NULL, effect_execution_active = FALSE, attempt = attempt + 1 WHERE id = $1 AND status NOT IN ('pending', 'running') AND NOT (kind = 'effect' AND effect_execution_active) RETURNING *",
        None,
    )
}
impl RestartStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct ResetDependencyFailedDependentsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn reset_dependency_failed_dependents() -> ResetDependencyFailedDependentsStmt {
    ResetDependencyFailedDependentsStmt(
        "WITH RECURSIVE dependents AS ( SELECT bd.build_id FROM build_dependencies bd WHERE bd.dependency_build_id = $1 UNION SELECT bd.build_id FROM build_dependencies bd JOIN dependents d ON bd.dependency_build_id = d.build_id ) UPDATE builds SET status = 'pending', started_at = NULL, completed_at = NULL, log_path = NULL, build_output_path = NULL, error_message = NULL, started_notified_at = NULL, effective_features = NULL, attempt = attempt + 1 WHERE id IN (SELECT build_id FROM dependents) AND status = 'dependency_failed' RETURNING *",
        None,
    )
}
impl ResetDependencyFailedDependentsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct SetClosureSizeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_closure_size() -> SetClosureSizeStmt {
    SetClosureSizeStmt("UPDATE builds SET closure_size = $1 WHERE id = $2", None)
}
impl SetClosureSizeStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        closure_size: &'a i64,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (closure_size, postgres_types::Type::INT8),
                (id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[closure_size, id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        SetClosureSizeParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetClosureSizeStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetClosureSizeParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.closure_size, &params.id))
    }
}
pub struct SetEffectiveFeaturesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_effective_features() -> SetEffectiveFeaturesStmt {
    SetEffectiveFeaturesStmt(
        "UPDATE builds SET effective_features = $1 WHERE id = $2",
        None,
    )
}
impl SetEffectiveFeaturesStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::ArraySql<Item = T1>,
    >(
        &'s self,
        client: &'c C,
        features: &'a T2,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (features, postgres_types::Type::TEXT_ARRAY),
                (id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[features, id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql, T2: crate::ArraySql<Item = T1>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        SetEffectiveFeaturesParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetEffectiveFeaturesStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetEffectiveFeaturesParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.features, &params.id))
    }
}
pub struct MarkSignedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_signed() -> MarkSignedStmt {
    MarkSignedStmt("UPDATE builds SET signed = true WHERE id = $1", None)
}
impl MarkSignedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct GetCompletedByDrvPathsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_completed_by_drv_paths() -> GetCompletedByDrvPathsStmt {
    GetCompletedByDrvPathsStmt(
        "SELECT DISTINCT ON (drv_path) * FROM builds WHERE drv_path = ANY($1) AND status = 'succeeded' AND kind = 'build' ORDER BY drv_path, completed_at DESC",
        None,
    )
}
impl GetCompletedByDrvPathsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::ArraySql<Item = T1>,
    >(
        &'s self,
        client: &'c C,
        drv_paths: &'a T2,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [drv_paths],
            typed_params: Some([(drv_paths, postgres_types::Type::TEXT_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct ListPinnedIdsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_pinned_ids() -> ListPinnedIdsStmt {
    ListPinnedIdsStmt("SELECT id FROM builds WHERE keep = true", None)
}
impl ListPinnedIdsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 0> {
        UuidUuidQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct SuccessfulBuildRootsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn successful_build_roots() -> SuccessfulBuildRootsStmt {
    SuccessfulBuildRootsStmt(
        "WITH project_limits AS ( SELECT id, COALESCE(($1::jsonb ->> name)::bigint, $2::bigint) AS build_limit FROM projects ), candidates AS ( SELECT b.id, e.jobset_id, b.job_name, b.system, CASE WHEN j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL THEN COALESCE(e.source_scope, 'branch:' || COALESCE(j.branch, 'HEAD')) END AS branch_scope, e.evaluation_time, b.completed_at, pl.build_limit, COALESCE( (SELECT array_agg(bp.path) FROM build_products bp WHERE bp.build_id = b.id), (SELECT array_agg(o.path) FROM build_outputs o WHERE o.build = b.id AND o.path IS NOT NULL), (SELECT array_agg(v #>> '{}') FROM jsonb_each( CASE WHEN jsonb_typeof(b.outputs) = 'object' THEN b.outputs ELSE '{}'::jsonb END ) AS output(k, v) WHERE jsonb_typeof(v) = 'string'), ARRAY[b.build_output_path] ) AS output_paths FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id JOIN project_limits pl ON pl.id = j.project_id WHERE pl.build_limit > 0 AND b.status = 'succeeded' AND NOT b.is_aggregate AND NOT starts_with(b.job_name, $3::text) AND e.pr_number IS NULL AND (e.source_scope IS NULL OR e.source_scope LIKE 'branch:%') ), ranked AS ( SELECT id, output_paths, row_number() OVER ( PARTITION BY jobset_id, job_name, system, branch_scope ORDER BY evaluation_time DESC, completed_at DESC NULLS LAST, id DESC ) <= build_limit AS keep FROM candidates WHERE output_paths <@ $4::text[] ) SELECT unnest(output_paths) AS path, NULL::text AS root_target FROM ranked WHERE keep UNION SELECT bp.gc_root_path AS path, bp.path AS root_target FROM ranked r JOIN build_products bp ON bp.build_id = r.id WHERE NOT r.keep AND bp.gc_root_path IS NOT NULL",
        None,
    )
}
impl SuccessfulBuildRootsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::JsonSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::ArraySql<Item = T3>,
    >(
        &'s self,
        client: &'c C,
        project_limits: &'a T1,
        default_limit: &'a i64,
        dependency_prefix: &'a T2,
        rooted_paths: &'a T4,
    ) -> SuccessfulBuildRootsQuery<'c, 'a, 's, C, SuccessfulBuildRoots, 4> {
        SuccessfulBuildRootsQuery {
            client,
            params: [project_limits, default_limit, dependency_prefix, rooted_paths],
            typed_params: Some([
                (project_limits, postgres_types::Type::JSONB),
                (default_limit, postgres_types::Type::INT8),
                (dependency_prefix, postgres_types::Type::TEXT),
                (rooted_paths, postgres_types::Type::TEXT_ARRAY),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<SuccessfulBuildRootsBorrowed, tokio_postgres::Error> {
                Ok(SuccessfulBuildRootsBorrowed {
                    path: row.try_get(0)?,
                    root_target: row.try_get(1)?,
                })
            },
            mapper: |it| SuccessfulBuildRoots::from(it),
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::JsonSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::ArraySql<Item = T3>,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        SuccessfulBuildRootsParams<T1, T2, T3, T4>,
        SuccessfulBuildRootsQuery<'c, 'a, 's, C, SuccessfulBuildRoots, 4>,
        C,
    > for SuccessfulBuildRootsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a SuccessfulBuildRootsParams<T1, T2, T3, T4>,
    ) -> SuccessfulBuildRootsQuery<'c, 'a, 's, C, SuccessfulBuildRoots, 4> {
        self.bind(
            client,
            &params.project_limits,
            &params.default_limit,
            &params.dependency_prefix,
            &params.rooted_paths,
        )
    }
}
pub struct ListRootedDrvPathsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_rooted_drv_paths() -> ListRootedDrvPathsStmt {
    ListRootedDrvPathsStmt(
        "SELECT DISTINCT drv_path FROM builds WHERE status IN ('pending', 'running') OR (status != 'succeeded' AND completed_at > NOW() - make_interval(secs => $1::bigint))",
        None,
    )
}
impl ListRootedDrvPathsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        max_age_secs: &'a i64,
    ) -> StringQuery<'c, 'a, 's, C, String, 1> {
        StringQuery {
            client,
            params: [max_age_secs],
            typed_params: Some([(max_age_secs, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it.into(),
        }
    }
}
pub struct SetKeepStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_keep() -> SetKeepStmt {
    SetKeepStmt(
        "UPDATE builds SET keep = $1 WHERE id = $2 RETURNING *",
        None,
    )
}
impl SetKeepStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        keep: &'a bool,
        id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [keep, id],
            typed_params: Some([
                (keep, postgres_types::Type::BOOL),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        SetKeepParams,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for SetKeepStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a SetKeepParams,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.keep, &params.id)
    }
}
pub struct SetBuilderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_builder() -> SetBuilderStmt {
    SetBuilderStmt("UPDATE builds SET builder_id = $1 WHERE id = $2", None)
}
impl SetBuilderStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        builder_id: &'a uuid::Uuid,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (builder_id, postgres_types::Type::UUID),
                (id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[builder_id, id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        SetBuilderParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetBuilderStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetBuilderParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.builder_id, &params.id))
    }
}
pub struct SetAgentStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_agent() -> SetAgentStmt {
    SetAgentStmt(
        "UPDATE builds SET agent_machine_id = $1, effect_execution_active = ( kind = 'effect' AND $1::uuid != '00000000-0000-0000-0000-000000000000' ) WHERE id = $2 AND status = 'running'",
        None,
    )
}
impl SetAgentStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        machine_id: &'a uuid::Uuid,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (machine_id, postgres_types::Type::UUID),
                (id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id, id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        SetAgentParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetAgentStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetAgentParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.machine_id, &params.id))
    }
}
pub struct AcknowledgeEffectStoppedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn acknowledge_effect_stopped() -> AcknowledgeEffectStoppedStmt {
    AcknowledgeEffectStoppedStmt(
        "UPDATE builds SET agent_machine_id = NULL, effect_execution_active = FALSE WHERE id = $1 AND kind = 'effect' AND status = 'cancelled' AND effect_execution_active AND agent_machine_id = $2 AND retry_count = $3 RETURNING id",
        None,
    )
}
impl AcknowledgeEffectStoppedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        machine_id: &'a uuid::Uuid,
        attempt: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        UuidUuidQuery {
            client,
            params: [id, machine_id, attempt],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (machine_id, postgres_types::Type::UUID),
                (attempt, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        AcknowledgeEffectStoppedParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3>,
        C,
    > for AcknowledgeEffectStoppedStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a AcknowledgeEffectStoppedParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        self.bind(client, &params.id, &params.machine_id, &params.attempt)
    }
}
pub struct ReleaseUnhandedEffectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release_unhanded_effect() -> ReleaseUnhandedEffectStmt {
    ReleaseUnhandedEffectStmt(
        "UPDATE builds SET agent_machine_id = NULL, effect_execution_active = FALSE WHERE id = $1 AND kind = 'effect' AND status = 'cancelled' AND effect_execution_active AND agent_machine_id IS NOT NULL RETURNING id",
        None,
    )
}
impl ReleaseUnhandedEffectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct RecordAssignedEffectOutcomeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_assigned_effect_outcome() -> RecordAssignedEffectOutcomeStmt {
    RecordAssignedEffectOutcomeStmt(
        "UPDATE builds SET status = $1, completed_at = NOW(), error_message = $2, created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $3 AND kind = 'effect' AND status IN ('running', 'cancelled') AND effect_execution_active AND agent_machine_id = $4 AND retry_count = $5 RETURNING id",
        None,
    )
}
impl RecordAssignedEffectOutcomeStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql>(
        &'s self,
        client: &'c C,
        status: &'a T1,
        error_message: &'a Option<T2>,
        id: &'a uuid::Uuid,
        machine_id: &'a uuid::Uuid,
        attempt: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 5> {
        UuidUuidQuery {
            client,
            params: [status, error_message, id, machine_id, attempt],
            typed_params: Some([
                (status, postgres_types::Type::TEXT),
                (error_message, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
                (machine_id, postgres_types::Type::UUID),
                (attempt, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        RecordAssignedEffectOutcomeParams<T1, T2>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 5>,
        C,
    > for RecordAssignedEffectOutcomeStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a RecordAssignedEffectOutcomeParams<T1, T2>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 5> {
        self.bind(
            client,
            &params.status,
            &params.error_message,
            &params.id,
            &params.machine_id,
            &params.attempt,
        )
    }
}
pub struct FinalizeAssignedEffectAttemptStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn finalize_assigned_effect_attempt() -> FinalizeAssignedEffectAttemptStmt {
    FinalizeAssignedEffectAttemptStmt(
        "UPDATE builds SET log_path = $1, build_output_path = $2, effect_execution_active = FALSE WHERE id = $3 AND kind = 'effect' AND status = $4 AND effect_execution_active AND agent_machine_id = $5 AND retry_count = $6 RETURNING id",
        None,
    )
}
impl FinalizeAssignedEffectAttemptStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::StringSql,
        T3: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        log_path: &'a Option<T1>,
        build_output_path: &'a Option<T2>,
        id: &'a uuid::Uuid,
        status: &'a T3,
        machine_id: &'a uuid::Uuid,
        attempt: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 6> {
        UuidUuidQuery {
            client,
            params: [log_path, build_output_path, id, status, machine_id, attempt],
            typed_params: Some([
                (log_path, postgres_types::Type::TEXT),
                (build_output_path, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
                (status, postgres_types::Type::TEXT),
                (machine_id, postgres_types::Type::UUID),
                (attempt, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql, T3: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        FinalizeAssignedEffectAttemptParams<T1, T2, T3>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 6>,
        C,
    > for FinalizeAssignedEffectAttemptStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a FinalizeAssignedEffectAttemptParams<T1, T2, T3>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 6> {
        self.bind(
            client,
            &params.log_path,
            &params.build_output_path,
            &params.id,
            &params.status,
            &params.machine_id,
            &params.attempt,
        )
    }
}
pub struct ReleaseTerminalEffectAttemptStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release_terminal_effect_attempt() -> ReleaseTerminalEffectAttemptStmt {
    ReleaseTerminalEffectAttemptStmt(
        "UPDATE builds SET effect_execution_active = FALSE WHERE id = $1 AND kind = 'effect' AND status NOT IN ('pending', 'running', 'cancelled') AND effect_execution_active AND retry_count = $2 RETURNING id",
        None,
    )
}
impl ReleaseTerminalEffectAttemptStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        attempt: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [id, attempt],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (attempt, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ReleaseTerminalEffectAttemptParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for ReleaseTerminalEffectAttemptStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ReleaseTerminalEffectAttemptParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.id, &params.attempt)
    }
}
pub struct ForceReleaseEffectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn force_release_effect() -> ForceReleaseEffectStmt {
    ForceReleaseEffectStmt(
        "UPDATE builds SET status = 'cancelled', completed_at = NOW(), agent_machine_id = NULL, effect_execution_active = FALSE, created_notified_at = COALESCE(created_notified_at, NOW()) WHERE id = $1 AND kind = 'effect' AND status IN ('running', 'cancelled') AND effect_execution_active AND agent_machine_id IS NOT NULL AND error_message = $2 RETURNING *",
        None,
    )
}
impl ForceReleaseEffectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        outcome_unknown_error: &'a T1,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        BuildRowQuery {
            client,
            params: [id, outcome_unknown_error],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (outcome_unknown_error, postgres_types::Type::TEXT),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ForceReleaseEffectParams<T1>,
        BuildRowQuery<'c, 'a, 's, C, BuildRow, 2>,
        C,
    > for ForceReleaseEffectStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ForceReleaseEffectParams<T1>,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 2> {
        self.bind(client, &params.id, &params.outcome_unknown_error)
    }
}
pub struct QuarantineOrphanedEffectsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn quarantine_orphaned_effects() -> QuarantineOrphanedEffectsStmt {
    QuarantineOrphanedEffectsStmt(
        "UPDATE builds SET error_message = $1 WHERE kind = 'effect' AND status IN ('running', 'cancelled') AND effect_execution_active AND agent_machine_id IS NOT NULL AND NOT (id = ANY($2)) AND error_message IS DISTINCT FROM $1",
        None,
    )
}
impl QuarantineOrphanedEffectsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::StringSql,
        T2: crate::ArraySql<Item = uuid::Uuid>,
    >(
        &'s self,
        client: &'c C,
        outcome_unknown_error: &'a T1,
        active_build_ids: &'a T2,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (outcome_unknown_error, postgres_types::Type::TEXT),
                (active_build_ids, postgres_types::Type::UUID_ARRAY),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[outcome_unknown_error, active_build_ids],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<
    'a,
    C: GenericClient + Send + Sync,
    T1: crate::StringSql,
    T2: crate::ArraySql<Item = uuid::Uuid>,
>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        QuarantineOrphanedEffectsParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for QuarantineOrphanedEffectsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a QuarantineOrphanedEffectsParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.outcome_unknown_error,
            &params.active_build_ids,
        ))
    }
}
pub struct ReleaseOrphanedTerminalEffectsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release_orphaned_terminal_effects() -> ReleaseOrphanedTerminalEffectsStmt {
    ReleaseOrphanedTerminalEffectsStmt(
        "UPDATE builds SET effect_execution_active = FALSE WHERE kind = 'effect' AND status NOT IN ('pending', 'running', 'cancelled') AND effect_execution_active",
        None,
    )
}
impl ReleaseOrphanedTerminalEffectsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 0]> =
            Some([]);
        crate::client::async_::execute(
            client,
            self.0,
            &[],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ListConstituentsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_constituents() -> ListConstituentsStmt {
    ListConstituentsStmt(
        "SELECT b.* FROM builds b JOIN build_dependencies bd ON b.id = bd.dependency_build_id WHERE bd.build_id = $1 ORDER BY b.created_at",
        None,
    )
}
impl ListConstituentsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        build_id: &'a uuid::Uuid,
    ) -> BuildRowQuery<'c, 'a, 's, C, BuildRow, 1> {
        BuildRowQuery {
            client,
            params: [build_id],
            typed_params: Some([(build_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BuildRowBorrowed, tokio_postgres::Error> {
                    Ok(BuildRowBorrowed {
                        id: row.try_get(0)?,
                        evaluation_id: row.try_get(1)?,
                        job_name: row.try_get(2)?,
                        drv_path: row.try_get(3)?,
                        status: row.try_get(4)?,
                        started_at: row.try_get(5)?,
                        completed_at: row.try_get(6)?,
                        log_path: row.try_get(7)?,
                        build_output_path: row.try_get(8)?,
                        error_message: row.try_get(9)?,
                        priority: row.try_get(10)?,
                        retry_count: row.try_get(11)?,
                        max_retries: row.try_get(12)?,
                        notification_pending_since: row.try_get(13)?,
                        outputs: row.try_get(14)?,
                        is_aggregate: row.try_get(15)?,
                        constituents: row.try_get(16)?,
                        builder_id: row.try_get(17)?,
                        signed: row.try_get(18)?,
                        system: row.try_get(19)?,
                        keep: row.try_get(20)?,
                        created_at: row.try_get(21)?,
                        is_fod: row.try_get(22)?,
                        fod_hash: row.try_get(23)?,
                        meta_description: row.try_get(24)?,
                        meta_license: row.try_get(25)?,
                        meta_homepage: row.try_get(26)?,
                        meta_maintainers: row.try_get(27)?,
                        required_features: row.try_get(28)?,
                        agent_machine_id: row.try_get(29)?,
                        started_notified_at: row.try_get(30)?,
                        effective_features: row.try_get(31)?,
                        agent_losses: row.try_get(32)?,
                        closure_size: row.try_get(33)?,
                        kind: row.try_get(34)?,
                        effect_execution_active: row.try_get(35)?,
                        attempt: row.try_get(36)?,
                        created_notified_at: row.try_get(37)?,
                    })
                },
            mapper: |it| BuildRow::from(it),
        }
    }
}
pub struct DeleteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete() -> DeleteStmt {
    DeleteStmt("DELETE FROM builds WHERE id = $1", None)
}
impl DeleteStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct DeleteUnreachedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_unreached() -> DeleteUnreachedStmt {
    DeleteUnreachedStmt(
        "WITH RECURSIVE reached (id) AS ( SELECT unnest($1::uuid[]) UNION SELECT bd.dependency_build_id FROM build_dependencies bd JOIN reached r ON bd.build_id = r.id ) DELETE FROM builds WHERE evaluation_id = $2 AND id NOT IN (SELECT id FROM reached)",
        None,
    )
}
impl DeleteUnreachedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        kept: &'a T1,
        evaluation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (kept, postgres_types::Type::UUID_ARRAY),
                (evaluation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[kept, evaluation_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        DeleteUnreachedParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteUnreachedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteUnreachedParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.kept, &params.evaluation_id))
    }
}
pub struct BrokeInStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn broke_in() -> BrokeInStmt {
    BrokeInStmt(
        "WITH current_build AS ( SELECT b.job_name, b.system, e.jobset_id, e.source_scope, e.evaluation_time, j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL AS multi_ref FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = $1 AND e.pr_number IS NULL ), history AS ( SELECT b.id, b.status, e.commit_hash, e.commit_subject, e.evaluation_time FROM current_build c JOIN evaluations e ON e.jobset_id = c.jobset_id AND e.pr_number IS NULL AND (NOT c.multi_ref OR e.source_scope = c.source_scope OR e.source_scope IS NULL OR c.source_scope IS NULL) AND e.evaluation_time <= c.evaluation_time JOIN builds b ON b.evaluation_id = e.id AND b.job_name = c.job_name AND b.system IS NOT DISTINCT FROM c.system ), last_success AS ( SELECT * FROM history WHERE status = 'succeeded' ORDER BY evaluation_time DESC LIMIT 1 ) SELECT red.id AS build_id, red.commit_hash, red.commit_subject, green.id AS last_success_build_id, green.commit_hash AS last_success_commit FROM last_success green JOIN LATERAL ( SELECT * FROM history WHERE history.evaluation_time > green.evaluation_time AND history.status NOT IN ('pending', 'running', 'succeeded', 'cancelled', 'aborted') ORDER BY history.evaluation_time LIMIT 1 ) red ON TRUE",
        None,
    )
}
impl BrokeInStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
    ) -> BrokeInQuery<'c, 'a, 's, C, BrokeIn, 1> {
        BrokeInQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<BrokeInBorrowed, tokio_postgres::Error> {
                    Ok(BrokeInBorrowed {
                        build_id: row.try_get(0)?,
                        commit_hash: row.try_get(1)?,
                        commit_subject: row.try_get(2)?,
                        last_success_build_id: row.try_get(3)?,
                        last_success_commit: row.try_get(4)?,
                    })
                },
            mapper: |it| BrokeIn::from(it),
        }
    }
}
pub struct JobHistoryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn job_history() -> JobHistoryStmt {
    JobHistoryStmt(
        "WITH current_build AS ( SELECT b.job_name, b.system, e.jobset_id, e.source_scope, e.evaluation_time, j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL AS multi_ref FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = $1 AND e.pr_number IS NULL ) SELECT b.id AS build_id, b.status, e.commit_hash, e.evaluation_time, b.started_at, b.completed_at, b.closure_size FROM current_build c JOIN evaluations e ON e.jobset_id = c.jobset_id AND e.pr_number IS NULL AND (NOT c.multi_ref OR e.source_scope = c.source_scope OR e.source_scope IS NULL OR c.source_scope IS NULL) AND e.evaluation_time < c.evaluation_time JOIN builds b ON b.evaluation_id = e.id AND b.job_name = c.job_name AND b.system IS NOT DISTINCT FROM c.system AND b.status NOT IN ('pending', 'running') ORDER BY e.evaluation_time DESC LIMIT $2",
        None,
    )
}
impl JobHistoryStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        limit: &'a i64,
    ) -> JobHistoryQuery<'c, 'a, 's, C, JobHistory, 2> {
        JobHistoryQuery {
            client,
            params: [id, limit],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (limit, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<JobHistoryBorrowed, tokio_postgres::Error> {
                    Ok(JobHistoryBorrowed {
                        build_id: row.try_get(0)?,
                        status: row.try_get(1)?,
                        commit_hash: row.try_get(2)?,
                        evaluation_time: row.try_get(3)?,
                        started_at: row.try_get(4)?,
                        completed_at: row.try_get(5)?,
                        closure_size: row.try_get(6)?,
                    })
                },
            mapper: |it| JobHistory::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        JobHistoryParams,
        JobHistoryQuery<'c, 'a, 's, C, JobHistory, 2>,
        C,
    > for JobHistoryStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a JobHistoryParams,
    ) -> JobHistoryQuery<'c, 'a, 's, C, JobHistory, 2> {
        self.bind(client, &params.id, &params.limit)
    }
}
pub struct ExpectedDurationsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn expected_durations() -> ExpectedDurationsStmt {
    ExpectedDurationsStmt(
        "SELECT cur.id AS build_id, (percentile_cont(0.5) WITHIN GROUP (ORDER BY past.secs))::bigint AS expected_secs FROM builds cur JOIN evaluations ce ON ce.id = cur.evaluation_id CROSS JOIN LATERAL ( SELECT EXTRACT(EPOCH FROM b.completed_at - b.started_at) AS secs FROM ( SELECT id, evaluation_time FROM evaluations WHERE jobset_id = ce.jobset_id ORDER BY evaluation_time DESC LIMIT 200 ) e JOIN builds b ON b.evaluation_id = e.id AND b.job_name = cur.job_name WHERE b.status = 'succeeded' AND b.started_at IS NOT NULL AND b.completed_at IS NOT NULL AND b.system IS NOT DISTINCT FROM cur.system AND b.id <> cur.id AND NOT EXISTS ( SELECT 1 FROM builds earlier WHERE earlier.drv_path = b.drv_path AND earlier.status = 'succeeded' AND earlier.completed_at < b.started_at ) ORDER BY e.evaluation_time DESC LIMIT 10 ) past WHERE cur.id = ANY($1) GROUP BY cur.id HAVING percentile_cont(0.5) WITHIN GROUP (ORDER BY past.secs) >= 1",
        None,
    )
}
impl ExpectedDurationsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        ids: &'a T1,
    ) -> ExpectedDurationsQuery<'c, 'a, 's, C, ExpectedDurations, 1> {
        ExpectedDurationsQuery {
            client,
            params: [ids],
            typed_params: Some([(ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ExpectedDurations, tokio_postgres::Error> {
                    Ok(ExpectedDurations {
                        build_id: row.try_get(0)?,
                        expected_secs: row.try_get(1)?,
                    })
                },
            mapper: |it| ExpectedDurations::from(it),
        }
    }
}
pub struct ProjectHasRunningEffectStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn project_has_running_effect() -> ProjectHasRunningEffectStmt {
    ProjectHasRunningEffectStmt(
        "SELECT EXISTS ( SELECT 1 FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE j.project_id = $1 AND b.kind = 'effect' AND ( b.status = 'running' OR (b.status = 'cancelled' AND b.effect_execution_active) ) AND b.evaluation_id != $2 ) AS running",
        None,
    )
}
impl ProjectHasRunningEffectStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        evaluation_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [project_id, evaluation_id],
            typed_params: Some([
                (project_id, postgres_types::Type::UUID),
                (evaluation_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ProjectHasRunningEffectParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for ProjectHasRunningEffectStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ProjectHasRunningEffectParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.project_id, &params.evaluation_id)
    }
}
pub struct ProjectHasActiveEffectAmongStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn project_has_active_effect_among() -> ProjectHasActiveEffectAmongStmt {
    ProjectHasActiveEffectAmongStmt(
        "SELECT EXISTS ( SELECT 1 FROM builds b JOIN evaluations e ON e.id = b.evaluation_id JOIN jobsets j ON j.id = e.jobset_id WHERE b.id = ANY($1) AND j.project_id = $2 AND b.kind = 'effect' AND b.evaluation_id != $3 ) AS active",
        None,
    )
}
impl ProjectHasActiveEffectAmongStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        active_build_ids: &'a T1,
        project_id: &'a uuid::Uuid,
        evaluation_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 3> {
        BoolQuery {
            client,
            params: [active_build_ids, project_id, evaluation_id],
            typed_params: Some([
                (active_build_ids, postgres_types::Type::UUID_ARRAY),
                (project_id, postgres_types::Type::UUID),
                (evaluation_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ProjectHasActiveEffectAmongParams<T1>,
        BoolQuery<'c, 'a, 's, C, bool, 3>,
        C,
    > for ProjectHasActiveEffectAmongStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ProjectHasActiveEffectAmongParams<T1>,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 3> {
        self.bind(
            client,
            &params.active_build_ids,
            &params.project_id,
            &params.evaluation_id,
        )
    }
}
