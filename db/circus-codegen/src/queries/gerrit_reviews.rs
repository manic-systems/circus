// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct ClaimParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub change_ref: T1,
    pub verified: i16,
}
#[derive(Debug)]
pub struct MarkPostedParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub change_ref: T1,
    pub verified: i16,
}
#[derive(Debug)]
pub struct MarkFailedParams<T1: crate::StringSql, T2: crate::StringSql> {
    pub error: T1,
    pub project_id: uuid::Uuid,
    pub change_ref: T2,
    pub verified: i16,
}
#[derive(Debug)]
pub struct ReleaseParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub change_ref: T1,
    pub verified: i16,
}
#[derive(Debug)]
pub struct PostedVerdictParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub change_ref: T1,
}
#[derive(Debug)]
pub struct ForgetParams<T1: crate::StringSql> {
    pub project_id: uuid::Uuid,
    pub change_ref: T1,
}
#[derive(Debug, Clone, PartialEq)]
pub struct GerritVerdictRow {
    pub project_id: uuid::Uuid,
    pub change_ref: String,
    pub commit_hash: String,
    pub evaluation_ids: Vec<uuid::Uuid>,
    pub verified: i16,
}
pub struct GerritVerdictRowBorrowed<'a> {
    pub project_id: uuid::Uuid,
    pub change_ref: &'a str,
    pub commit_hash: &'a str,
    pub evaluation_ids: crate::ArrayIterator<'a, uuid::Uuid>,
    pub verified: i16,
}
impl<'a> From<GerritVerdictRowBorrowed<'a>> for GerritVerdictRow {
    fn from(
        GerritVerdictRowBorrowed {
            project_id,
            change_ref,
            commit_hash,
            evaluation_ids,
            verified,
        }: GerritVerdictRowBorrowed<'a>,
    ) -> Self {
        Self {
            project_id,
            change_ref: change_ref.into(),
            commit_hash: commit_hash.into(),
            evaluation_ids: evaluation_ids.map(|v| v).collect(),
            verified,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct GerritVerdictRowQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GerritVerdictRowBorrowed, tokio_postgres::Error>,
    mapper: fn(GerritVerdictRowBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GerritVerdictRowQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GerritVerdictRowBorrowed) -> R,
    ) -> GerritVerdictRowQuery<'c, 'a, 's, C, R, N> {
        GerritVerdictRowQuery {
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
pub struct I16Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i16, tokio_postgres::Error>,
    mapper: fn(i16) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I16Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i16) -> R) -> I16Query<'c, 'a, 's, C, R, N> {
        I16Query {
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
pub struct ListDueStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_due() -> ListDueStmt {
    ListDueStmt(
        "WITH latest AS ( SELECT DISTINCT ON (e.jobset_id, e.pr_head_branch) e.id, j.project_id, e.pr_head_branch, e.commit_hash, e.status FROM evaluations e JOIN jobsets j ON j.id = e.jobset_id JOIN notification_configs nc ON nc.project_id = j.project_id AND nc.notification_type = 'gerrit_review' AND nc.enabled WHERE e.pr_head_branch LIKE 'refs/changes/%' AND e.evaluation_time > NOW() - INTERVAL '7 days' ORDER BY e.jobset_id, e.pr_head_branch, e.evaluation_time DESC ), graded AS ( SELECT l.*, l.status IN ('pending', 'running') OR EXISTS ( SELECT 1 FROM builds b WHERE b.evaluation_id = l.id AND b.status IN ('pending', 'running') ) AS unfinished, l.status IN ('failed', 'timed_out') OR EXISTS ( SELECT 1 FROM builds b WHERE b.evaluation_id = l.id AND b.status NOT IN ('succeeded', 'unsupported_system') AND b.job_name NOT LIKE 'drv:%' ) AS failed, EXISTS ( SELECT 1 FROM builds b WHERE b.evaluation_id = l.id AND b.status <> 'unsupported_system' AND b.job_name NOT LIKE 'drv:%' ) AS ran FROM latest l ), verdicts AS ( SELECT project_id, pr_head_branch AS change_ref, commit_hash, ARRAY_AGG( id ORDER BY id ) AS evaluation_ids, CASE WHEN BOOL_OR(failed) THEN -1 ELSE 1 END::SMALLINT AS verified FROM graded GROUP BY project_id, pr_head_branch, commit_hash HAVING NOT BOOL_OR(unfinished) AND NOT BOOL_OR(status = 'cancelled') AND ( BOOL_OR(failed) OR BOOL_OR(ran) ) ) SELECT v.project_id, v.change_ref, v.commit_hash, v.evaluation_ids, v.verified FROM verdicts v WHERE NOT EXISTS ( SELECT 1 FROM gerrit_reviews r WHERE r.project_id = v.project_id AND r.change_ref = v.change_ref AND r.verified = v.verified )",
        None,
    )
}
impl ListDueStmt {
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
    ) -> GerritVerdictRowQuery<'c, 'a, 's, C, GerritVerdictRow, 0> {
        GerritVerdictRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GerritVerdictRowBorrowed, tokio_postgres::Error> {
                Ok(GerritVerdictRowBorrowed {
                    project_id: row.try_get(0)?,
                    change_ref: row.try_get(1)?,
                    commit_hash: row.try_get(2)?,
                    evaluation_ids: row.try_get(3)?,
                    verified: row.try_get(4)?,
                })
            },
            mapper: |it| GerritVerdictRow::from(it),
        }
    }
}
pub struct ClaimStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn claim() -> ClaimStmt {
    ClaimStmt(
        "INSERT INTO gerrit_reviews (project_id, change_ref, verified) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING RETURNING project_id",
        None,
    )
}
impl ClaimStmt {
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
        change_ref: &'a T1,
        verified: &'a i16,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        UuidUuidQuery {
            client,
            params: [project_id, change_ref, verified],
            typed_params: Some([
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
                (verified, postgres_types::Type::INT2),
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
        ClaimParams<T1>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3>,
        C,
    > for ClaimStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ClaimParams<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        self.bind(
            client,
            &params.project_id,
            &params.change_ref,
            &params.verified,
        )
    }
}
pub struct MarkPostedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_posted() -> MarkPostedStmt {
    MarkPostedStmt(
        "UPDATE gerrit_reviews SET posted_at = NOW() WHERE project_id =$1 AND change_ref =$2 AND verified =$3",
        None,
    )
}
impl MarkPostedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        change_ref: &'a T1,
        verified: &'a i16,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
                (verified, postgres_types::Type::INT2),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[project_id, change_ref, verified],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        MarkPostedParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for MarkPostedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a MarkPostedParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.project_id,
            &params.change_ref,
            &params.verified,
        ))
    }
}
pub struct MarkFailedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_failed() -> MarkFailedStmt {
    MarkFailedStmt(
        "UPDATE gerrit_reviews SET error =$1 WHERE project_id =$2 AND change_ref =$3 AND verified =$4",
        None,
    )
}
impl MarkFailedStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql, T2: crate::StringSql>(
        &'s self,
        client: &'c C,
        error: &'a T1,
        project_id: &'a uuid::Uuid,
        change_ref: &'a T2,
        verified: &'a i16,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (error, postgres_types::Type::TEXT),
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
                (verified, postgres_types::Type::INT2),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[error, project_id, change_ref, verified],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql, T2: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        MarkFailedParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for MarkFailedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a MarkFailedParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.error,
            &params.project_id,
            &params.change_ref,
            &params.verified,
        ))
    }
}
pub struct ReleaseStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release() -> ReleaseStmt {
    ReleaseStmt(
        "DELETE FROM gerrit_reviews WHERE project_id =$1 AND change_ref =$2 AND verified =$3 AND posted_at IS NULL",
        None,
    )
}
impl ReleaseStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        change_ref: &'a T1,
        verified: &'a i16,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
                (verified, postgres_types::Type::INT2),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[project_id, change_ref, verified],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        ReleaseParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for ReleaseStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a ReleaseParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.project_id,
            &params.change_ref,
            &params.verified,
        ))
    }
}
pub struct PostedVerdictStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn posted_verdict() -> PostedVerdictStmt {
    PostedVerdictStmt(
        "SELECT verified FROM gerrit_reviews WHERE project_id =$1 AND change_ref =$2 AND posted_at IS NOT NULL ORDER BY posted_at DESC LIMIT 1",
        None,
    )
}
impl PostedVerdictStmt {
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
        change_ref: &'a T1,
    ) -> I16Query<'c, 'a, 's, C, i16, 2> {
        I16Query {
            client,
            params: [project_id, change_ref],
            typed_params: Some([
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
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
        PostedVerdictParams<T1>,
        I16Query<'c, 'a, 's, C, i16, 2>,
        C,
    > for PostedVerdictStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a PostedVerdictParams<T1>,
    ) -> I16Query<'c, 'a, 's, C, i16, 2> {
        self.bind(client, &params.project_id, &params.change_ref)
    }
}
pub struct ForgetStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn forget() -> ForgetStmt {
    ForgetStmt(
        "DELETE FROM gerrit_reviews WHERE project_id =$1 AND change_ref =$2",
        None,
    )
}
impl ForgetStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        project_id: &'a uuid::Uuid,
        change_ref: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (project_id, postgres_types::Type::UUID),
                (change_ref, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[project_id, change_ref],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        ForgetParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for ForgetStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a ForgetParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.project_id, &params.change_ref))
    }
}
