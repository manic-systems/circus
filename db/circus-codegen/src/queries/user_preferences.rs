// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct SetTimeParams<T1: crate::StringSql, T2: crate::StringSql> {
    pub user_id: uuid::Uuid,
    pub time_zone: Option<T1>,
    pub clock: T2,
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetTime {
    pub time_zone: Option<String>,
    pub clock: String,
}
pub struct GetTimeBorrowed<'a> {
    pub time_zone: Option<&'a str>,
    pub clock: &'a str,
}
impl<'a> From<GetTimeBorrowed<'a>> for GetTime {
    fn from(GetTimeBorrowed { time_zone, clock }: GetTimeBorrowed<'a>) -> Self {
        Self {
            time_zone: time_zone.map(|v| v.into()),
            clock: clock.into(),
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct GetTimeQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GetTimeBorrowed, tokio_postgres::Error>,
    mapper: fn(GetTimeBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetTimeQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(GetTimeBorrowed) -> R) -> GetTimeQuery<'c, 'a, 's, C, R, N> {
        GetTimeQuery {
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
pub struct GetTimeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_time() -> GetTimeStmt {
    GetTimeStmt(
        "SELECT time_zone, clock FROM user_preferences WHERE user_id = $1",
        None,
    )
}
impl GetTimeStmt {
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
        user_id: &'a uuid::Uuid,
    ) -> GetTimeQuery<'c, 'a, 's, C, GetTime, 1> {
        GetTimeQuery {
            client,
            params: [user_id],
            typed_params: Some([(user_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<GetTimeBorrowed, tokio_postgres::Error> {
                    Ok(GetTimeBorrowed {
                        time_zone: row.try_get(0)?,
                        clock: row.try_get(1)?,
                    })
                },
            mapper: |it| GetTime::from(it),
        }
    }
}
pub struct SetTimeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_time() -> SetTimeStmt {
    SetTimeStmt(
        "INSERT INTO user_preferences (user_id, time_zone, clock) VALUES ($1, $2, $3) ON CONFLICT (user_id) DO UPDATE SET time_zone = EXCLUDED.time_zone, clock = EXCLUDED.clock",
        None,
    )
}
impl SetTimeStmt {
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
        user_id: &'a uuid::Uuid,
        time_zone: &'a Option<T1>,
        clock: &'a T2,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (user_id, postgres_types::Type::UUID),
                (time_zone, postgres_types::Type::TEXT),
                (clock, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[user_id, time_zone, clock],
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
        SetTimeParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetTimeStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetTimeParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.user_id, &params.time_zone, &params.clock))
    }
}
