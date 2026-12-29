// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct RegisterParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::ArraySql<Item = T3>,
    T5: crate::StringSql,
    T6: crate::ArraySql<Item = T5>,
    T7: crate::StringSql,
    T8: crate::ArraySql<Item = T7>,
    T9: crate::StringSql,
    T10: crate::StringSql,
> {
    pub machine_id: uuid::Uuid,
    pub name: T1,
    pub hostname: T2,
    pub systems: T4,
    pub supported_features: T6,
    pub mandatory_features: T8,
    pub speed_factor: f32,
    pub cpu_count: i32,
    pub max_jobs: i32,
    pub proto_version: T9,
    pub ephemeral: bool,
    pub auth_kind: T10,
}
#[derive(Debug)]
pub struct CreateJoinedParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::BytesSql,
    T5: crate::StringSql,
> {
    pub machine_id: uuid::Uuid,
    pub name: T1,
    pub hostname: T2,
    pub proto_version: T3,
    pub session_token_hash: T4,
    pub join_token: T5,
}
#[derive(Clone, Copy, Debug)]
pub struct HeartbeatParams {
    pub load1: f32,
    pub load5: f32,
    pub load15: f32,
    pub cpu_psi_avg10: f32,
    pub mem_psi_avg10: f32,
    pub io_psi_avg10: f32,
    pub current_jobs: i32,
    pub mem_total: i64,
    pub mem_used: i64,
    pub store_free: i64,
    pub build_dir_free: i64,
    pub machine_id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq)]
pub struct BuilderSessionRow {
    pub machine_id: uuid::Uuid,
    pub name: String,
    pub hostname: String,
    pub systems: Vec<String>,
    pub supported_features: Vec<String>,
    pub mandatory_features: Vec<String>,
    pub speed_factor: f32,
    pub cpu_count: i32,
    pub max_jobs: i32,
    pub proto_version: String,
    pub last_seen: Option<jiff::Timestamp>,
    pub current_jobs: i32,
    pub load1: Option<f32>,
    pub load5: Option<f32>,
    pub load15: Option<f32>,
    pub mem_total: Option<i64>,
    pub mem_used: Option<i64>,
    pub store_free: Option<i64>,
    pub build_dir_free: Option<i64>,
    pub cpu_psi_avg10: Option<f32>,
    pub mem_psi_avg10: Option<f32>,
    pub io_psi_avg10: Option<f32>,
    pub connected: bool,
    pub builds_succeeded: i64,
    pub builds_failed: i64,
    pub consecutive_failures: i32,
    pub disabled_until: Option<jiff::Timestamp>,
    pub created_at: jiff::Timestamp,
    pub updated_at: jiff::Timestamp,
    pub ephemeral: bool,
    pub auth_kind: String,
    pub session_token_hash: Option<Vec<u8>>,
    pub join_token: Option<String>,
    pub revoked_at: Option<jiff::Timestamp>,
}
pub struct BuilderSessionRowBorrowed<'a> {
    pub machine_id: uuid::Uuid,
    pub name: &'a str,
    pub hostname: &'a str,
    pub systems: crate::ArrayIterator<'a, &'a str>,
    pub supported_features: crate::ArrayIterator<'a, &'a str>,
    pub mandatory_features: crate::ArrayIterator<'a, &'a str>,
    pub speed_factor: f32,
    pub cpu_count: i32,
    pub max_jobs: i32,
    pub proto_version: &'a str,
    pub last_seen: Option<jiff::Timestamp>,
    pub current_jobs: i32,
    pub load1: Option<f32>,
    pub load5: Option<f32>,
    pub load15: Option<f32>,
    pub mem_total: Option<i64>,
    pub mem_used: Option<i64>,
    pub store_free: Option<i64>,
    pub build_dir_free: Option<i64>,
    pub cpu_psi_avg10: Option<f32>,
    pub mem_psi_avg10: Option<f32>,
    pub io_psi_avg10: Option<f32>,
    pub connected: bool,
    pub builds_succeeded: i64,
    pub builds_failed: i64,
    pub consecutive_failures: i32,
    pub disabled_until: Option<jiff::Timestamp>,
    pub created_at: jiff::Timestamp,
    pub updated_at: jiff::Timestamp,
    pub ephemeral: bool,
    pub auth_kind: &'a str,
    pub session_token_hash: Option<&'a [u8]>,
    pub join_token: Option<&'a str>,
    pub revoked_at: Option<jiff::Timestamp>,
}
impl<'a> From<BuilderSessionRowBorrowed<'a>> for BuilderSessionRow {
    fn from(
        BuilderSessionRowBorrowed {
            machine_id,
            name,
            hostname,
            systems,
            supported_features,
            mandatory_features,
            speed_factor,
            cpu_count,
            max_jobs,
            proto_version,
            last_seen,
            current_jobs,
            load1,
            load5,
            load15,
            mem_total,
            mem_used,
            store_free,
            build_dir_free,
            cpu_psi_avg10,
            mem_psi_avg10,
            io_psi_avg10,
            connected,
            builds_succeeded,
            builds_failed,
            consecutive_failures,
            disabled_until,
            created_at,
            updated_at,
            ephemeral,
            auth_kind,
            session_token_hash,
            join_token,
            revoked_at,
        }: BuilderSessionRowBorrowed<'a>,
    ) -> Self {
        Self {
            machine_id,
            name: name.into(),
            hostname: hostname.into(),
            systems: systems.map(|v| v.into()).collect(),
            supported_features: supported_features.map(|v| v.into()).collect(),
            mandatory_features: mandatory_features.map(|v| v.into()).collect(),
            speed_factor,
            cpu_count,
            max_jobs,
            proto_version: proto_version.into(),
            last_seen,
            current_jobs,
            load1,
            load5,
            load15,
            mem_total,
            mem_used,
            store_free,
            build_dir_free,
            cpu_psi_avg10,
            mem_psi_avg10,
            io_psi_avg10,
            connected,
            builds_succeeded,
            builds_failed,
            consecutive_failures,
            disabled_until,
            created_at,
            updated_at,
            ephemeral,
            auth_kind: auth_kind.into(),
            session_token_hash: session_token_hash.map(|v| v.into()),
            join_token: join_token.map(|v| v.into()),
            revoked_at,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct BuilderSessionRowQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error>,
    mapper: fn(BuilderSessionRowBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BuilderSessionRowQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(BuilderSessionRowBorrowed) -> R,
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, R, N> {
        BuilderSessionRowQuery {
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
pub struct ListStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list() -> ListStmt {
    ListStmt(
        "SELECT * FROM builder_sessions ORDER BY connected DESC, updated_at DESC",
        None,
    )
}
impl ListStmt {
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
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, BuilderSessionRow, 0> {
        BuilderSessionRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error> {
                Ok(BuilderSessionRowBorrowed {
                    machine_id: row.try_get(0)?,
                    name: row.try_get(1)?,
                    hostname: row.try_get(2)?,
                    systems: row.try_get(3)?,
                    supported_features: row.try_get(4)?,
                    mandatory_features: row.try_get(5)?,
                    speed_factor: row.try_get(6)?,
                    cpu_count: row.try_get(7)?,
                    max_jobs: row.try_get(8)?,
                    proto_version: row.try_get(9)?,
                    last_seen: row.try_get(10)?,
                    current_jobs: row.try_get(11)?,
                    load1: row.try_get(12)?,
                    load5: row.try_get(13)?,
                    load15: row.try_get(14)?,
                    mem_total: row.try_get(15)?,
                    mem_used: row.try_get(16)?,
                    store_free: row.try_get(17)?,
                    build_dir_free: row.try_get(18)?,
                    cpu_psi_avg10: row.try_get(19)?,
                    mem_psi_avg10: row.try_get(20)?,
                    io_psi_avg10: row.try_get(21)?,
                    connected: row.try_get(22)?,
                    builds_succeeded: row.try_get(23)?,
                    builds_failed: row.try_get(24)?,
                    consecutive_failures: row.try_get(25)?,
                    disabled_until: row.try_get(26)?,
                    created_at: row.try_get(27)?,
                    updated_at: row.try_get(28)?,
                    ephemeral: row.try_get(29)?,
                    auth_kind: row.try_get(30)?,
                    session_token_hash: row.try_get(31)?,
                    join_token: row.try_get(32)?,
                    revoked_at: row.try_get(33)?,
                })
            },
            mapper: |it| BuilderSessionRow::from(it),
        }
    }
}
pub struct ListConnectedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_connected() -> ListConnectedStmt {
    ListConnectedStmt(
        "SELECT * FROM builder_sessions WHERE connected = TRUE ORDER BY updated_at DESC",
        None,
    )
}
impl ListConnectedStmt {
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
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, BuilderSessionRow, 0> {
        BuilderSessionRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error> {
                Ok(BuilderSessionRowBorrowed {
                    machine_id: row.try_get(0)?,
                    name: row.try_get(1)?,
                    hostname: row.try_get(2)?,
                    systems: row.try_get(3)?,
                    supported_features: row.try_get(4)?,
                    mandatory_features: row.try_get(5)?,
                    speed_factor: row.try_get(6)?,
                    cpu_count: row.try_get(7)?,
                    max_jobs: row.try_get(8)?,
                    proto_version: row.try_get(9)?,
                    last_seen: row.try_get(10)?,
                    current_jobs: row.try_get(11)?,
                    load1: row.try_get(12)?,
                    load5: row.try_get(13)?,
                    load15: row.try_get(14)?,
                    mem_total: row.try_get(15)?,
                    mem_used: row.try_get(16)?,
                    store_free: row.try_get(17)?,
                    build_dir_free: row.try_get(18)?,
                    cpu_psi_avg10: row.try_get(19)?,
                    mem_psi_avg10: row.try_get(20)?,
                    io_psi_avg10: row.try_get(21)?,
                    connected: row.try_get(22)?,
                    builds_succeeded: row.try_get(23)?,
                    builds_failed: row.try_get(24)?,
                    consecutive_failures: row.try_get(25)?,
                    disabled_until: row.try_get(26)?,
                    created_at: row.try_get(27)?,
                    updated_at: row.try_get(28)?,
                    ephemeral: row.try_get(29)?,
                    auth_kind: row.try_get(30)?,
                    session_token_hash: row.try_get(31)?,
                    join_token: row.try_get(32)?,
                    revoked_at: row.try_get(33)?,
                })
            },
            mapper: |it| BuilderSessionRow::from(it),
        }
    }
}
pub struct GetStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get() -> GetStmt {
    GetStmt("SELECT * FROM builder_sessions WHERE machine_id =$1", None)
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
        machine_id: &'a uuid::Uuid,
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, BuilderSessionRow, 1> {
        BuilderSessionRowQuery {
            client,
            params: [machine_id],
            typed_params: Some([(machine_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error> {
                Ok(BuilderSessionRowBorrowed {
                    machine_id: row.try_get(0)?,
                    name: row.try_get(1)?,
                    hostname: row.try_get(2)?,
                    systems: row.try_get(3)?,
                    supported_features: row.try_get(4)?,
                    mandatory_features: row.try_get(5)?,
                    speed_factor: row.try_get(6)?,
                    cpu_count: row.try_get(7)?,
                    max_jobs: row.try_get(8)?,
                    proto_version: row.try_get(9)?,
                    last_seen: row.try_get(10)?,
                    current_jobs: row.try_get(11)?,
                    load1: row.try_get(12)?,
                    load5: row.try_get(13)?,
                    load15: row.try_get(14)?,
                    mem_total: row.try_get(15)?,
                    mem_used: row.try_get(16)?,
                    store_free: row.try_get(17)?,
                    build_dir_free: row.try_get(18)?,
                    cpu_psi_avg10: row.try_get(19)?,
                    mem_psi_avg10: row.try_get(20)?,
                    io_psi_avg10: row.try_get(21)?,
                    connected: row.try_get(22)?,
                    builds_succeeded: row.try_get(23)?,
                    builds_failed: row.try_get(24)?,
                    consecutive_failures: row.try_get(25)?,
                    disabled_until: row.try_get(26)?,
                    created_at: row.try_get(27)?,
                    updated_at: row.try_get(28)?,
                    ephemeral: row.try_get(29)?,
                    auth_kind: row.try_get(30)?,
                    session_token_hash: row.try_get(31)?,
                    join_token: row.try_get(32)?,
                    revoked_at: row.try_get(33)?,
                })
            },
            mapper: |it| BuilderSessionRow::from(it),
        }
    }
}
pub struct RecordOutcomeSucceededStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_outcome_succeeded() -> RecordOutcomeSucceededStmt {
    RecordOutcomeSucceededStmt(
        "UPDATE builder_sessions SET builds_succeeded = builds_succeeded + 1, consecutive_failures = 0, disabled_until = NULL, updated_at = NOW() WHERE machine_id =$1",
        None,
    )
}
impl RecordOutcomeSucceededStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct RecordOutcomeFailedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_outcome_failed() -> RecordOutcomeFailedStmt {
    RecordOutcomeFailedStmt(
        "UPDATE builder_sessions SET builds_failed = builds_failed + 1, consecutive_failures = LEAST(consecutive_failures + 1, 4), disabled_until = NOW() + make_interval( secs => 60.0 * power(3, LEAST(consecutive_failures + 1, 4) - 1) + (random() * 30)::int ), updated_at = NOW() WHERE machine_id =$1",
        None,
    )
}
impl RecordOutcomeFailedStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct RecordBuildFailureStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_build_failure() -> RecordBuildFailureStmt {
    RecordBuildFailureStmt(
        "UPDATE builder_sessions SET builds_failed = builds_failed + 1, updated_at = NOW() WHERE machine_id =$1",
        None,
    )
}
impl RecordBuildFailureStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct IsSchedulableStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn is_schedulable() -> IsSchedulableStmt {
    IsSchedulableStmt(
        "SELECT disabled_until IS NULL OR disabled_until <= NOW() FROM builder_sessions WHERE machine_id =$1",
        None,
    )
}
impl IsSchedulableStmt {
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
        machine_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [machine_id],
            typed_params: Some([(machine_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct PruneStaleEphemeralStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn prune_stale_ephemeral() -> PruneStaleEphemeralStmt {
    PruneStaleEphemeralStmt(
        "DELETE FROM builder_sessions WHERE ephemeral = TRUE AND ( ( connected = FALSE AND ( last_seen IS NULL OR last_seen < NOW() - make_interval(secs => $1) ) ) OR ( connected = TRUE AND last_seen IS NOT NULL AND last_seen < NOW() - make_interval(secs => $1) ) )",
        None,
    )
}
impl PruneStaleEphemeralStmt {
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
        ttl_secs: &'a f64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(ttl_secs, postgres_types::Type::FLOAT8)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ttl_secs],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ResetAllConnectedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn reset_all_connected() -> ResetAllConnectedStmt {
    ResetAllConnectedStmt(
        "UPDATE builder_sessions SET connected = FALSE WHERE connected = TRUE",
        None,
    )
}
impl ResetAllConnectedStmt {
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
pub struct RegisterStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn register() -> RegisterStmt {
    RegisterStmt(
        "INSERT INTO builder_sessions ( machine_id, name, hostname, systems, supported_features, mandatory_features, speed_factor, cpu_count, max_jobs, proto_version, ephemeral, auth_kind, connected, last_seen, updated_at ) VALUES ( $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, TRUE, NOW(), NOW() ) ON CONFLICT (machine_id) DO UPDATE SET name = EXCLUDED.name, hostname = EXCLUDED.hostname, systems = EXCLUDED.systems, supported_features = EXCLUDED.supported_features, mandatory_features = EXCLUDED.mandatory_features, speed_factor = EXCLUDED.speed_factor, cpu_count = EXCLUDED.cpu_count, max_jobs = EXCLUDED.max_jobs, proto_version = EXCLUDED.proto_version, ephemeral = EXCLUDED.ephemeral, auth_kind = EXCLUDED.auth_kind, connected = TRUE, last_seen = NOW(), revoked_at = NULL, updated_at = NOW() WHERE builder_sessions.auth_kind = EXCLUDED.auth_kind AND ( builder_sessions.revoked_at IS NULL OR EXCLUDED.auth_kind = 'token' )",
        None,
    )
}
impl RegisterStmt {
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
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::ArraySql<Item = T3>,
        T5: crate::StringSql,
        T6: crate::ArraySql<Item = T5>,
        T7: crate::StringSql,
        T8: crate::ArraySql<Item = T7>,
        T9: crate::StringSql,
        T10: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        machine_id: &'a uuid::Uuid,
        name: &'a T1,
        hostname: &'a T2,
        systems: &'a T4,
        supported_features: &'a T6,
        mandatory_features: &'a T8,
        speed_factor: &'a f32,
        cpu_count: &'a i32,
        max_jobs: &'a i32,
        proto_version: &'a T9,
        ephemeral: &'a bool,
        auth_kind: &'a T10,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<
            [(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 12],
        > = Some([
            (machine_id, postgres_types::Type::UUID),
            (name, postgres_types::Type::TEXT),
            (hostname, postgres_types::Type::TEXT),
            (systems, postgres_types::Type::TEXT_ARRAY),
            (supported_features, postgres_types::Type::TEXT_ARRAY),
            (mandatory_features, postgres_types::Type::TEXT_ARRAY),
            (speed_factor, postgres_types::Type::FLOAT4),
            (cpu_count, postgres_types::Type::INT4),
            (max_jobs, postgres_types::Type::INT4),
            (proto_version, postgres_types::Type::TEXT),
            (ephemeral, postgres_types::Type::BOOL),
            (auth_kind, postgres_types::Type::TEXT),
        ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                machine_id,
                name,
                hostname,
                systems,
                supported_features,
                mandatory_features,
                speed_factor,
                cpu_count,
                max_jobs,
                proto_version,
                ephemeral,
                auth_kind,
            ],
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
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::ArraySql<Item = T3>,
    T5: crate::StringSql,
    T6: crate::ArraySql<Item = T5>,
    T7: crate::StringSql,
    T8: crate::ArraySql<Item = T7>,
    T9: crate::StringSql,
    T10: crate::StringSql,
>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        RegisterParams<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for RegisterStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a RegisterParams<T1, T2, T3, T4, T5, T6, T7, T8, T9, T10>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.machine_id,
            &params.name,
            &params.hostname,
            &params.systems,
            &params.supported_features,
            &params.mandatory_features,
            &params.speed_factor,
            &params.cpu_count,
            &params.max_jobs,
            &params.proto_version,
            &params.ephemeral,
            &params.auth_kind,
        ))
    }
}
pub struct CreateJoinedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_joined() -> CreateJoinedStmt {
    CreateJoinedStmt(
        "INSERT INTO builder_sessions ( machine_id, name, hostname, proto_version, auth_kind, session_token_hash, join_token, connected ) VALUES ( $1, $2, $3, $4, 'session', $5, $6, FALSE )",
        None,
    )
}
impl CreateJoinedStmt {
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
        T2: crate::StringSql,
        T3: crate::StringSql,
        T4: crate::BytesSql,
        T5: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        machine_id: &'a uuid::Uuid,
        name: &'a T1,
        hostname: &'a T2,
        proto_version: &'a T3,
        session_token_hash: &'a T4,
        join_token: &'a T5,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 6]> =
            Some([
                (machine_id, postgres_types::Type::UUID),
                (name, postgres_types::Type::TEXT),
                (hostname, postgres_types::Type::TEXT),
                (proto_version, postgres_types::Type::TEXT),
                (session_token_hash, postgres_types::Type::BYTEA),
                (join_token, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                machine_id,
                name,
                hostname,
                proto_version,
                session_token_hash,
                join_token,
            ],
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
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::BytesSql,
    T5: crate::StringSql,
>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        CreateJoinedParams<T1, T2, T3, T4, T5>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateJoinedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateJoinedParams<T1, T2, T3, T4, T5>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.machine_id,
            &params.name,
            &params.hostname,
            &params.proto_version,
            &params.session_token_hash,
            &params.join_token,
        ))
    }
}
pub struct GetBySessionHashStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_by_session_hash() -> GetBySessionHashStmt {
    GetBySessionHashStmt(
        "SELECT * FROM builder_sessions WHERE session_token_hash = $1 AND revoked_at IS NULL",
        None,
    )
}
impl GetBySessionHashStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        session_token_hash: &'a T1,
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, BuilderSessionRow, 1> {
        BuilderSessionRowQuery {
            client,
            params: [session_token_hash],
            typed_params: Some([(session_token_hash, postgres_types::Type::BYTEA)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error> {
                Ok(BuilderSessionRowBorrowed {
                    machine_id: row.try_get(0)?,
                    name: row.try_get(1)?,
                    hostname: row.try_get(2)?,
                    systems: row.try_get(3)?,
                    supported_features: row.try_get(4)?,
                    mandatory_features: row.try_get(5)?,
                    speed_factor: row.try_get(6)?,
                    cpu_count: row.try_get(7)?,
                    max_jobs: row.try_get(8)?,
                    proto_version: row.try_get(9)?,
                    last_seen: row.try_get(10)?,
                    current_jobs: row.try_get(11)?,
                    load1: row.try_get(12)?,
                    load5: row.try_get(13)?,
                    load15: row.try_get(14)?,
                    mem_total: row.try_get(15)?,
                    mem_used: row.try_get(16)?,
                    store_free: row.try_get(17)?,
                    build_dir_free: row.try_get(18)?,
                    cpu_psi_avg10: row.try_get(19)?,
                    mem_psi_avg10: row.try_get(20)?,
                    io_psi_avg10: row.try_get(21)?,
                    connected: row.try_get(22)?,
                    builds_succeeded: row.try_get(23)?,
                    builds_failed: row.try_get(24)?,
                    consecutive_failures: row.try_get(25)?,
                    disabled_until: row.try_get(26)?,
                    created_at: row.try_get(27)?,
                    updated_at: row.try_get(28)?,
                    ephemeral: row.try_get(29)?,
                    auth_kind: row.try_get(30)?,
                    session_token_hash: row.try_get(31)?,
                    join_token: row.try_get(32)?,
                    revoked_at: row.try_get(33)?,
                })
            },
            mapper: |it| BuilderSessionRow::from(it),
        }
    }
}
pub struct ActiveByNameStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn active_by_name() -> ActiveByNameStmt {
    ActiveByNameStmt(
        "SELECT * FROM builder_sessions WHERE name = $1 AND revoked_at IS NULL FOR UPDATE",
        None,
    )
}
impl ActiveByNameStmt {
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
        name: &'a T1,
    ) -> BuilderSessionRowQuery<'c, 'a, 's, C, BuilderSessionRow, 1> {
        BuilderSessionRowQuery {
            client,
            params: [name],
            typed_params: Some([(name, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<BuilderSessionRowBorrowed, tokio_postgres::Error> {
                Ok(BuilderSessionRowBorrowed {
                    machine_id: row.try_get(0)?,
                    name: row.try_get(1)?,
                    hostname: row.try_get(2)?,
                    systems: row.try_get(3)?,
                    supported_features: row.try_get(4)?,
                    mandatory_features: row.try_get(5)?,
                    speed_factor: row.try_get(6)?,
                    cpu_count: row.try_get(7)?,
                    max_jobs: row.try_get(8)?,
                    proto_version: row.try_get(9)?,
                    last_seen: row.try_get(10)?,
                    current_jobs: row.try_get(11)?,
                    load1: row.try_get(12)?,
                    load5: row.try_get(13)?,
                    load15: row.try_get(14)?,
                    mem_total: row.try_get(15)?,
                    mem_used: row.try_get(16)?,
                    store_free: row.try_get(17)?,
                    build_dir_free: row.try_get(18)?,
                    cpu_psi_avg10: row.try_get(19)?,
                    mem_psi_avg10: row.try_get(20)?,
                    io_psi_avg10: row.try_get(21)?,
                    connected: row.try_get(22)?,
                    builds_succeeded: row.try_get(23)?,
                    builds_failed: row.try_get(24)?,
                    consecutive_failures: row.try_get(25)?,
                    disabled_until: row.try_get(26)?,
                    created_at: row.try_get(27)?,
                    updated_at: row.try_get(28)?,
                    ephemeral: row.try_get(29)?,
                    auth_kind: row.try_get(30)?,
                    session_token_hash: row.try_get(31)?,
                    join_token: row.try_get(32)?,
                    revoked_at: row.try_get(33)?,
                })
            },
            mapper: |it| BuilderSessionRow::from(it),
        }
    }
}
pub struct RevokeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn revoke() -> RevokeStmt {
    RevokeStmt(
        "UPDATE builder_sessions SET revoked_at = NOW(), session_token_hash = NULL, connected = FALSE, updated_at = NOW() WHERE machine_id = $1 AND auth_kind = 'session' AND revoked_at IS NULL",
        None,
    )
}
impl RevokeStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct RetireStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn retire() -> RetireStmt {
    RetireStmt(
        "UPDATE builder_sessions SET revoked_at = NOW(), session_token_hash = NULL, connected = FALSE, updated_at = NOW() WHERE machine_id = $1 AND revoked_at IS NULL",
        None,
    )
}
impl RetireStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct RevokedAmongStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn revoked_among() -> RevokedAmongStmt {
    RevokedAmongStmt(
        "SELECT machine_id FROM builder_sessions WHERE machine_id = ANY ($1) AND revoked_at IS NOT NULL",
        None,
    )
}
impl RevokedAmongStmt {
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
        machine_ids: &'a T1,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [machine_ids],
            typed_params: Some([(machine_ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct MarkDisconnectedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_disconnected() -> MarkDisconnectedStmt {
    MarkDisconnectedStmt(
        "UPDATE builder_sessions SET connected = FALSE, updated_at = NOW() WHERE machine_id = $1",
        None,
    )
}
impl MarkDisconnectedStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct TouchStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn touch() -> TouchStmt {
    TouchStmt(
        "UPDATE builder_sessions SET updated_at = NOW() WHERE machine_id = $1",
        None,
    )
}
impl TouchStmt {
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
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(machine_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[machine_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct HeartbeatStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn heartbeat() -> HeartbeatStmt {
    HeartbeatStmt(
        "UPDATE builder_sessions SET last_seen = NOW(), load1 = $1, load5 = $2, load15 = $3, cpu_psi_avg10 = $4, mem_psi_avg10 = $5, io_psi_avg10 = $6, current_jobs = $7, mem_total = $8, mem_used = $9, store_free = $10, build_dir_free = $11, updated_at = NOW() WHERE machine_id = $12",
        None,
    )
}
impl HeartbeatStmt {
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
        load1: &'a f32,
        load5: &'a f32,
        load15: &'a f32,
        cpu_psi_avg10: &'a f32,
        mem_psi_avg10: &'a f32,
        io_psi_avg10: &'a f32,
        current_jobs: &'a i32,
        mem_total: &'a i64,
        mem_used: &'a i64,
        store_free: &'a i64,
        build_dir_free: &'a i64,
        machine_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<
            [(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 12],
        > = Some([
            (load1, postgres_types::Type::FLOAT4),
            (load5, postgres_types::Type::FLOAT4),
            (load15, postgres_types::Type::FLOAT4),
            (cpu_psi_avg10, postgres_types::Type::FLOAT4),
            (mem_psi_avg10, postgres_types::Type::FLOAT4),
            (io_psi_avg10, postgres_types::Type::FLOAT4),
            (current_jobs, postgres_types::Type::INT4),
            (mem_total, postgres_types::Type::INT8),
            (mem_used, postgres_types::Type::INT8),
            (store_free, postgres_types::Type::INT8),
            (build_dir_free, postgres_types::Type::INT8),
            (machine_id, postgres_types::Type::UUID),
        ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                load1,
                load5,
                load15,
                cpu_psi_avg10,
                mem_psi_avg10,
                io_psi_avg10,
                current_jobs,
                mem_total,
                mem_used,
                store_free,
                build_dir_free,
                machine_id,
            ],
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
        HeartbeatParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for HeartbeatStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a HeartbeatParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.load1,
            &params.load5,
            &params.load15,
            &params.cpu_psi_avg10,
            &params.mem_psi_avg10,
            &params.io_psi_avg10,
            &params.current_jobs,
            &params.mem_total,
            &params.mem_used,
            &params.store_free,
            &params.build_dir_free,
            &params.machine_id,
        ))
    }
}
