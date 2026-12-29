// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct ReleaseSlotParams<T1: crate::StringSql> {
    pub slot: i32,
    pub store_path: T1,
}
#[derive(Debug, Clone, PartialEq)]
pub struct NixStoreRootRow {
    pub slot: i32,
    pub store_path: Option<String>,
}
pub struct NixStoreRootRowBorrowed<'a> {
    pub slot: i32,
    pub store_path: Option<&'a str>,
}
impl<'a> From<NixStoreRootRowBorrowed<'a>> for NixStoreRootRow {
    fn from(NixStoreRootRowBorrowed { slot, store_path }: NixStoreRootRowBorrowed<'a>) -> Self {
        Self {
            slot,
            store_path: store_path.map(|v| v.into()),
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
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
pub struct NixStoreRootRowQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<NixStoreRootRowBorrowed, tokio_postgres::Error>,
    mapper: fn(NixStoreRootRowBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> NixStoreRootRowQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(NixStoreRootRowBorrowed) -> R,
    ) -> NixStoreRootRowQuery<'c, 'a, 's, C, R, N> {
        NixStoreRootRowQuery {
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
pub struct FindSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn find_slot() -> FindSlotStmt {
    FindSlotStmt(
        "UPDATE nix_store_roots SET claimed_at = NOW() WHERE store_path = $1 RETURNING slot",
        None,
    )
}
impl FindSlotStmt {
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
        store_path: &'a T1,
    ) -> I32Query<'c, 'a, 's, C, i32, 1> {
        I32Query {
            client,
            params: [store_path],
            typed_params: Some([(store_path, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ClaimFreeSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn claim_free_slot() -> ClaimFreeSlotStmt {
    ClaimFreeSlotStmt(
        "UPDATE nix_store_roots SET store_path = $1, claimed_at = NOW() WHERE slot = ( SELECT slot FROM nix_store_roots WHERE store_path IS NULL ORDER BY slot LIMIT 1 FOR UPDATE SKIP LOCKED ) RETURNING slot",
        None,
    )
}
impl ClaimFreeSlotStmt {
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
        store_path: &'a T1,
    ) -> I32Query<'c, 'a, 's, C, i32, 1> {
        I32Query {
            client,
            params: [store_path],
            typed_params: Some([(store_path, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct AddSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn add_slot() -> AddSlotStmt {
    AddSlotStmt(
        "INSERT INTO nix_store_roots (slot, store_path) SELECT COALESCE(MAX(slot) + 1, 0), $1 FROM nix_store_roots RETURNING slot",
        None,
    )
}
impl AddSlotStmt {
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
        store_path: &'a T1,
    ) -> I32Query<'c, 'a, 's, C, i32, 1> {
        I32Query {
            client,
            params: [store_path],
            typed_params: Some([(store_path, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ReleaseSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release_slot() -> ReleaseSlotStmt {
    ReleaseSlotStmt(
        "UPDATE nix_store_roots SET store_path = NULL WHERE slot = $1 AND store_path = $2",
        None,
    )
}
impl ReleaseSlotStmt {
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
        slot: &'a i32,
        store_path: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (slot, postgres_types::Type::INT4),
                (store_path, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[slot, store_path],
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
        ReleaseSlotParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for ReleaseSlotStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a ReleaseSlotParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.slot, &params.store_path))
    }
}
pub struct ListSlotsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_slots() -> ListSlotsStmt {
    ListSlotsStmt(
        "SELECT slot, store_path FROM nix_store_roots ORDER BY slot",
        None,
    )
}
impl ListSlotsStmt {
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
    ) -> NixStoreRootRowQuery<'c, 'a, 's, C, NixStoreRootRow, 0> {
        NixStoreRootRowQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<NixStoreRootRowBorrowed, tokio_postgres::Error> {
                Ok(NixStoreRootRowBorrowed {
                    slot: row.try_get(0)?,
                    store_path: row.try_get(1)?,
                })
            },
            mapper: |it| NixStoreRootRow::from(it),
        }
    }
}
pub struct ListSlotsForStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_slots_for() -> ListSlotsForStmt {
    ListSlotsForStmt(
        "SELECT slot, store_path FROM nix_store_roots WHERE store_path = ANY($1) ORDER BY slot",
        None,
    )
}
impl ListSlotsForStmt {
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
        store_paths: &'a T2,
    ) -> NixStoreRootRowQuery<'c, 'a, 's, C, NixStoreRootRow, 1> {
        NixStoreRootRowQuery {
            client,
            params: [store_paths],
            typed_params: Some([(store_paths, postgres_types::Type::TEXT_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<NixStoreRootRowBorrowed, tokio_postgres::Error> {
                Ok(NixStoreRootRowBorrowed {
                    slot: row.try_get(0)?,
                    store_path: row.try_get(1)?,
                })
            },
            mapper: |it| NixStoreRootRow::from(it),
        }
    }
}
pub struct ListOrphanedSlotsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_orphaned_slots() -> ListOrphanedSlotsStmt {
    ListOrphanedSlotsStmt(
        "SELECT r.slot, r.store_path FROM nix_store_roots r WHERE r.store_path IS NOT NULL AND r.claimed_at < $1 AND NOT EXISTS ( SELECT 1 FROM narinfo_cache n WHERE n.store_path = r.store_path ) ORDER BY r.slot",
        None,
    )
}
impl ListOrphanedSlotsStmt {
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
        cutoff: &'a jiff::Timestamp,
    ) -> NixStoreRootRowQuery<'c, 'a, 's, C, NixStoreRootRow, 1> {
        NixStoreRootRowQuery {
            client,
            params: [cutoff],
            typed_params: Some([(cutoff, postgres_types::Type::TIMESTAMPTZ)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<NixStoreRootRowBorrowed, tokio_postgres::Error> {
                Ok(NixStoreRootRowBorrowed {
                    slot: row.try_get(0)?,
                    store_path: row.try_get(1)?,
                })
            },
            mapper: |it| NixStoreRootRow::from(it),
        }
    }
}
