// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct CreateParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::JsonSql,
> {
    pub name: T1,
    pub description: Option<T2>,
    pub repository_url: T3,
    pub cache_enabled: bool,
    pub cache_url: Option<T4>,
    pub cache_upstreams: T5,
}
#[derive(Clone, Copy, Debug)]
pub struct ListParams {
    pub limit: i64,
    pub offset: i64,
}
#[derive(Debug)]
pub struct UpdateParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::JsonSql,
> {
    pub name: T1,
    pub description: Option<T2>,
    pub repository_url: T3,
    pub cache_enabled: bool,
    pub cache_url: Option<T4>,
    pub cache_upstreams: T5,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct UpsertParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::JsonSql,
> {
    pub name: T1,
    pub description: Option<T2>,
    pub repository_url: T3,
    pub cache_enabled: bool,
    pub cache_url: Option<T4>,
    pub cache_upstreams: T5,
}
#[derive(Debug)]
pub struct UpsertDeclarativeParams<
    T1: crate::StringSql,
    T2: crate::StringSql,
    T3: crate::StringSql,
    T4: crate::StringSql,
    T5: crate::JsonSql,
> {
    pub name: T1,
    pub description: Option<T2>,
    pub repository_url: T3,
    pub cache_enabled: bool,
    pub cache_url: Option<T4>,
    pub cache_upstreams: T5,
    pub allow_runtime_mutation: Option<bool>,
}
#[derive(Debug)]
pub struct DeleteDeclarativeExceptParams<T1: crate::StringSql, T2: crate::ArraySql<Item = T1>> {
    pub allow_runtime_mutation_default: bool,
    pub names: T2,
}
#[derive(Clone, Copy, Debug)]
pub struct TryClaimDiscoveryParams {
    pub id: uuid::Uuid,
    pub min_interval_secs: f64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectRow {
    pub id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub repository_url: String,
    pub created_at: jiff::Timestamp,
    pub updated_at: jiff::Timestamp,
    pub cache_enabled: bool,
    pub cache_url: Option<String>,
    pub cache_upstreams: serde_json::Value,
    pub managed_declaratively: bool,
    pub allow_runtime_mutation: Option<bool>,
    pub last_discovered_at: Option<jiff::Timestamp>,
}
pub struct ProjectRowBorrowed<'a> {
    pub id: uuid::Uuid,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub repository_url: &'a str,
    pub created_at: jiff::Timestamp,
    pub updated_at: jiff::Timestamp,
    pub cache_enabled: bool,
    pub cache_url: Option<&'a str>,
    pub cache_upstreams: postgres_types::Json<&'a serde_json::value::RawValue>,
    pub managed_declaratively: bool,
    pub allow_runtime_mutation: Option<bool>,
    pub last_discovered_at: Option<jiff::Timestamp>,
}
impl<'a> From<ProjectRowBorrowed<'a>> for ProjectRow {
    fn from(
        ProjectRowBorrowed {
            id,
            name,
            description,
            repository_url,
            created_at,
            updated_at,
            cache_enabled,
            cache_url,
            cache_upstreams,
            managed_declaratively,
            allow_runtime_mutation,
            last_discovered_at,
        }: ProjectRowBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            description: description.map(|v| v.into()),
            repository_url: repository_url.into(),
            created_at,
            updated_at,
            cache_enabled,
            cache_url: cache_url.map(|v| v.into()),
            cache_upstreams: serde_json::from_str(cache_upstreams.0.get()).unwrap(),
            managed_declaratively,
            allow_runtime_mutation,
            last_discovered_at,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct ProjectRowQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ProjectRowBorrowed, tokio_postgres::Error>,
    mapper: fn(ProjectRowBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ProjectRowQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ProjectRowBorrowed) -> R,
    ) -> ProjectRowQuery<'c, 'a, 's, C, R, N> {
        ProjectRowQuery {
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
pub struct CreateStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create() -> CreateStmt {
    CreateStmt(
        "INSERT INTO projects (name, description, repository_url, cache_enabled, cache_url, cache_upstreams) VALUES ($1, $2, $3, $4, $5, $6) RETURNING *",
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
        T4: crate::StringSql,
        T5: crate::JsonSql,
    >(
        &'s self,
        client: &'c C,
        name: &'a T1,
        description: &'a Option<T2>,
        repository_url: &'a T3,
        cache_enabled: &'a bool,
        cache_url: &'a Option<T4>,
        cache_upstreams: &'a T5,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6> {
        ProjectRowQuery {
            client,
            params: [
                name,
                description,
                repository_url,
                cache_enabled,
                cache_url,
                cache_upstreams,
            ],
            typed_params: Some([
                (name, postgres_types::Type::VARCHAR),
                (description, postgres_types::Type::TEXT),
                (repository_url, postgres_types::Type::TEXT),
                (cache_enabled, postgres_types::Type::BOOL),
                (cache_url, postgres_types::Type::TEXT),
                (cache_upstreams, postgres_types::Type::JSONB),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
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
    T5: crate::JsonSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CreateParams<T1, T2, T3, T4, T5>,
        ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6>,
        C,
    > for CreateStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CreateParams<T1, T2, T3, T4, T5>,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6> {
        self.bind(
            client,
            &params.name,
            &params.description,
            &params.repository_url,
            &params.cache_enabled,
            &params.cache_url,
            &params.cache_upstreams,
        )
    }
}
pub struct GetStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get() -> GetStmt {
    GetStmt("SELECT * FROM projects WHERE id = $1", None)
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
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 1> {
        ProjectRowQuery {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
        }
    }
}
pub struct GetByNameStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_by_name() -> GetByNameStmt {
    GetByNameStmt("SELECT * FROM projects WHERE name = $1", None)
}
impl GetByNameStmt {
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
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 1> {
        ProjectRowQuery {
            client,
            params: [name],
            typed_params: Some([(name, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
        }
    }
}
pub struct ListStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list() -> ListStmt {
    ListStmt(
        "SELECT * FROM projects ORDER BY created_at DESC LIMIT $1 OFFSET $2",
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
        limit: &'a i64,
        offset: &'a i64,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 2> {
        ProjectRowQuery {
            client,
            params: [limit, offset],
            typed_params: Some([
                (limit, postgres_types::Type::INT8),
                (offset, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListParams,
        ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 2>,
        C,
    > for ListStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListParams,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 2> {
        self.bind(client, &params.limit, &params.offset)
    }
}
pub struct CountStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count() -> CountStmt {
    CountStmt("SELECT COUNT(*) FROM projects", None)
}
impl CountStmt {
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
    ) -> I64Query<'c, 'a, 's, C, i64, 0> {
        I64Query {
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
pub struct UpdateStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn update() -> UpdateStmt {
    UpdateStmt(
        "UPDATE projects SET name = $1, description = $2, repository_url = $3, cache_enabled = $4, cache_url = $5, cache_upstreams = $6 WHERE id = $7 RETURNING *",
        None,
    )
}
impl UpdateStmt {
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
        T5: crate::JsonSql,
    >(
        &'s self,
        client: &'c C,
        name: &'a T1,
        description: &'a Option<T2>,
        repository_url: &'a T3,
        cache_enabled: &'a bool,
        cache_url: &'a Option<T4>,
        cache_upstreams: &'a T5,
        id: &'a uuid::Uuid,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7> {
        ProjectRowQuery {
            client,
            params: [
                name,
                description,
                repository_url,
                cache_enabled,
                cache_url,
                cache_upstreams,
                id,
            ],
            typed_params: Some([
                (name, postgres_types::Type::VARCHAR),
                (description, postgres_types::Type::TEXT),
                (repository_url, postgres_types::Type::TEXT),
                (cache_enabled, postgres_types::Type::BOOL),
                (cache_url, postgres_types::Type::TEXT),
                (cache_upstreams, postgres_types::Type::JSONB),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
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
    T5: crate::JsonSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        UpdateParams<T1, T2, T3, T4, T5>,
        ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7>,
        C,
    > for UpdateStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a UpdateParams<T1, T2, T3, T4, T5>,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7> {
        self.bind(
            client,
            &params.name,
            &params.description,
            &params.repository_url,
            &params.cache_enabled,
            &params.cache_url,
            &params.cache_upstreams,
            &params.id,
        )
    }
}
pub struct UpsertStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert() -> UpsertStmt {
    UpsertStmt(
        "INSERT INTO projects (name, description, repository_url, cache_enabled, cache_url, cache_upstreams) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (name) DO UPDATE SET description = EXCLUDED.description, repository_url = EXCLUDED.repository_url, cache_enabled = EXCLUDED.cache_enabled, cache_url = EXCLUDED.cache_url, cache_upstreams = EXCLUDED.cache_upstreams RETURNING *",
        None,
    )
}
impl UpsertStmt {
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
        T5: crate::JsonSql,
    >(
        &'s self,
        client: &'c C,
        name: &'a T1,
        description: &'a Option<T2>,
        repository_url: &'a T3,
        cache_enabled: &'a bool,
        cache_url: &'a Option<T4>,
        cache_upstreams: &'a T5,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6> {
        ProjectRowQuery {
            client,
            params: [
                name,
                description,
                repository_url,
                cache_enabled,
                cache_url,
                cache_upstreams,
            ],
            typed_params: Some([
                (name, postgres_types::Type::VARCHAR),
                (description, postgres_types::Type::TEXT),
                (repository_url, postgres_types::Type::TEXT),
                (cache_enabled, postgres_types::Type::BOOL),
                (cache_url, postgres_types::Type::TEXT),
                (cache_upstreams, postgres_types::Type::JSONB),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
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
    T5: crate::JsonSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        UpsertParams<T1, T2, T3, T4, T5>,
        ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6>,
        C,
    > for UpsertStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a UpsertParams<T1, T2, T3, T4, T5>,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 6> {
        self.bind(
            client,
            &params.name,
            &params.description,
            &params.repository_url,
            &params.cache_enabled,
            &params.cache_url,
            &params.cache_upstreams,
        )
    }
}
pub struct UpsertDeclarativeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_declarative() -> UpsertDeclarativeStmt {
    UpsertDeclarativeStmt(
        "INSERT INTO projects ( name, description, repository_url, cache_enabled, cache_url, cache_upstreams, managed_declaratively, allow_runtime_mutation ) VALUES ( $1, $2, $3, $4, $5, $6, true, $7 ) ON CONFLICT (name) DO UPDATE SET description = EXCLUDED.description, repository_url = EXCLUDED.repository_url, cache_enabled = EXCLUDED.cache_enabled, cache_url = EXCLUDED.cache_url, cache_upstreams = EXCLUDED.cache_upstreams, managed_declaratively = true, allow_runtime_mutation = EXCLUDED.allow_runtime_mutation RETURNING *",
        None,
    )
}
impl UpsertDeclarativeStmt {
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
        T5: crate::JsonSql,
    >(
        &'s self,
        client: &'c C,
        name: &'a T1,
        description: &'a Option<T2>,
        repository_url: &'a T3,
        cache_enabled: &'a bool,
        cache_url: &'a Option<T4>,
        cache_upstreams: &'a T5,
        allow_runtime_mutation: &'a Option<bool>,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7> {
        ProjectRowQuery {
            client,
            params: [
                name,
                description,
                repository_url,
                cache_enabled,
                cache_url,
                cache_upstreams,
                allow_runtime_mutation,
            ],
            typed_params: Some([
                (name, postgres_types::Type::VARCHAR),
                (description, postgres_types::Type::TEXT),
                (repository_url, postgres_types::Type::TEXT),
                (cache_enabled, postgres_types::Type::BOOL),
                (cache_url, postgres_types::Type::TEXT),
                (cache_upstreams, postgres_types::Type::JSONB),
                (allow_runtime_mutation, postgres_types::Type::BOOL),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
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
    T5: crate::JsonSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        UpsertDeclarativeParams<T1, T2, T3, T4, T5>,
        ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7>,
        C,
    > for UpsertDeclarativeStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a UpsertDeclarativeParams<T1, T2, T3, T4, T5>,
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 7> {
        self.bind(
            client,
            &params.name,
            &params.description,
            &params.repository_url,
            &params.cache_enabled,
            &params.cache_url,
            &params.cache_upstreams,
            &params.allow_runtime_mutation,
        )
    }
}
pub struct DeleteDeclarativeExceptStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_declarative_except() -> DeleteDeclarativeExceptStmt {
    DeleteDeclarativeExceptStmt(
        "DELETE FROM projects WHERE managed_declaratively = true AND NOT COALESCE(allow_runtime_mutation, $1) AND NOT (name = ANY($2))",
        None,
    )
}
impl DeleteDeclarativeExceptStmt {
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
        allow_runtime_mutation_default: &'a bool,
        names: &'a T2,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (allow_runtime_mutation_default, postgres_types::Type::BOOL),
                (names, postgres_types::Type::TEXT_ARRAY),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[allow_runtime_mutation_default, names],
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
        DeleteDeclarativeExceptParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteDeclarativeExceptStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteDeclarativeExceptParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.allow_runtime_mutation_default,
            &params.names,
        ))
    }
}
pub struct ListWithoutActiveJobsetsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_without_active_jobsets() -> ListWithoutActiveJobsetsStmt {
    ListWithoutActiveJobsetsStmt(
        "SELECT p.* FROM projects p WHERE NOT EXISTS (SELECT 1 FROM jobsets j WHERE j.project_id = p.id)",
        None,
    )
}
impl ListWithoutActiveJobsetsStmt {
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
    ) -> ProjectRowQuery<'c, 'a, 's, C, ProjectRow, 0> {
        ProjectRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ProjectRowBorrowed, tokio_postgres::Error> {
                    Ok(ProjectRowBorrowed {
                        id: row.try_get(0)?,
                        name: row.try_get(1)?,
                        description: row.try_get(2)?,
                        repository_url: row.try_get(3)?,
                        created_at: row.try_get(4)?,
                        updated_at: row.try_get(5)?,
                        cache_enabled: row.try_get(6)?,
                        cache_url: row.try_get(7)?,
                        cache_upstreams: row.try_get(8)?,
                        managed_declaratively: row.try_get(9)?,
                        allow_runtime_mutation: row.try_get(10)?,
                        last_discovered_at: row.try_get(11)?,
                    })
                },
            mapper: |it| ProjectRow::from(it),
        }
    }
}
pub struct TryClaimDiscoveryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn try_claim_discovery() -> TryClaimDiscoveryStmt {
    TryClaimDiscoveryStmt(
        "UPDATE projects p SET last_discovered_at = NOW() WHERE p.id = $1 AND NOT EXISTS (SELECT 1 FROM jobsets j WHERE j.project_id = p.id) AND ( p.last_discovered_at IS NULL OR p.last_discovered_at < NOW() - make_interval(secs => $2) )",
        None,
    )
}
impl TryClaimDiscoveryStmt {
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
        min_interval_secs: &'a f64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (id, postgres_types::Type::UUID),
                (min_interval_secs, postgres_types::Type::FLOAT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, min_interval_secs],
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
        TryClaimDiscoveryParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for TryClaimDiscoveryStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a TryClaimDiscoveryParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.id, &params.min_interval_secs))
    }
}
pub struct DeleteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete() -> DeleteStmt {
    DeleteStmt("DELETE FROM projects WHERE id = $1", None)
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
