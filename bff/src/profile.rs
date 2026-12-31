//! One optional document per Authentik subject. A device must present the
//! version it saw, so a stale tab cannot overwrite another device's work.
use crate::access::Identity;
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    routing::get,
};
use kyss_shared::profile::{Profile, Snapshot};
use std::{sync::Arc, time::Duration};
use tokio::sync::Mutex;
use tokio_postgres::{Client, NoTls};

type Status = StatusCode;
type Db = Arc<Mutex<Option<Client>>>;

pub fn router() -> Router {
    Router::new()
        .route("/api/profile", get(read).put(write).delete(remove))
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Db::default())
}

async fn connection(db: &Db) -> Result<tokio::sync::MutexGuard<'_, Option<Client>>, Status> {
    let mut guard = tokio::time::timeout(Duration::from_secs(3), db.lock())
        .await
        .map_err(|_| Status::SERVICE_UNAVAILABLE)?;
    if guard.as_ref().is_none_or(Client::is_closed) {
        let mut config = tokio_postgres::Config::new();
        config
            .host("postgres-postgresql.database.svc.cluster.local")
            .dbname("kyss")
            .user("kyss_profile")
            .password(
                std::env::var("KYSS_PROFILE_PASSWORD").map_err(|_| Status::SERVICE_UNAVAILABLE)?,
            )
            .connect_timeout(Duration::from_secs(3));
        let (client, connection) = config
            .connect(NoTls)
            .await
            .map_err(|_| Status::SERVICE_UNAVAILABLE)?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        *guard = Some(client);
    }
    Ok(guard)
}

#[derive(Debug)]
enum Operation {
    Read,
    Save(Option<String>, String),
    Remove(String),
}

fn change(
    headers: &HeaderMap,
    id: &Identity,
    input: Snapshot,
    remove: bool,
) -> Result<Operation, Status> {
    if headers.get(header::ORIGIN).and_then(|h| h.to_str().ok()) != Some("https://kyss.bjoroy.me")
        || headers.get("x-kyss-profile").and_then(|h| h.to_str().ok()) != Some("1")
        || input.account != id.subject
    {
        return Err(Status::FORBIDDEN);
    }
    if let Some(rev) = input.revision.as_ref()
        && (rev.len() != 36 || !rev.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'))
    {
        return Err(Status::BAD_REQUEST);
    }
    if remove {
        return Ok(Operation::Remove(
            input.revision.ok_or(Status::BAD_REQUEST)?,
        ));
    }
    let profile = input
        .profile
        .filter(|p| p.valid(id.athens))
        .ok_or(Status::UNPROCESSABLE_ENTITY)?;
    Ok(Operation::Save(
        input.revision,
        serde_json::to_string(&profile).map_err(|_| Status::BAD_REQUEST)?,
    ))
}

async fn execute(db: Db, id: Identity, op: Operation) -> Result<Json<Snapshot>, Status> {
    let guard = connection(&db).await?;
    let client = guard.as_ref().ok_or(Status::SERVICE_UNAVAILABLE)?;
    let sub = &id.subject;
    let reading = matches!(&op, Operation::Read);
    let row=match op {
        Operation::Read=>client.query_opt("SELECT revision::text, document::text FROM profiles WHERE subject=$1",&[sub]).await,
        Operation::Save(None,doc)=>client.query_opt("INSERT INTO profiles(subject,document) VALUES ($1,$2::text::jsonb) ON CONFLICT DO NOTHING RETURNING revision::text,document::text",&[sub,&doc]).await,
        Operation::Save(Some(ref rev),doc)=>client.query_opt("UPDATE profiles SET document=$2::text::jsonb,revision=gen_random_uuid(),updated_at=now() WHERE subject=$1 AND revision::text=$3 RETURNING revision::text,document::text",&[sub,&doc,rev]).await,
        Operation::Remove(ref rev)=>client.query_opt("DELETE FROM profiles WHERE subject=$1 AND revision::text=$2 RETURNING NULL::text,NULL::text",&[sub,rev]).await
    }.map_err(|_|Status::SERVICE_UNAVAILABLE)?;
    if row.is_none() && !reading {
        return Err(Status::CONFLICT);
    }
    let revision = row.as_ref().and_then(|r| r.get::<_, Option<String>>(0));
    let profile = row
        .and_then(|r| r.get::<_, Option<String>>(1))
        .map(|d| serde_json::from_str::<Profile>(&d))
        .transpose()
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?;
    Ok(Json(Snapshot {
        account: id.subject,
        name: id.name,
        revision,
        profile,
    }))
}
async fn perform(db: Db, id: Identity, op: Operation) -> Result<Json<Snapshot>, Status> {
    tokio::time::timeout(Duration::from_secs(6), execute(db, id, op))
        .await
        .map_err(|_| Status::SERVICE_UNAVAILABLE)?
}
async fn read(
    State(db): State<Db>,
    Extension(id): Extension<Identity>,
) -> Result<Json<Snapshot>, Status> {
    perform(db, id, Operation::Read).await
}
async fn write(
    State(db): State<Db>,
    Extension(id): Extension<Identity>,
    headers: HeaderMap,
    Json(s): Json<Snapshot>,
) -> Result<Json<Snapshot>, Status> {
    let op = change(&headers, &id, s, false)?;
    perform(db, id, op).await
}
async fn remove(
    State(db): State<Db>,
    Extension(id): Extension<Identity>,
    headers: HeaderMap,
    Json(s): Json<Snapshot>,
) -> Result<Json<Snapshot>, Status> {
    let op = change(&headers, &id, s, true)?;
    perform(db, id, op).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn write_requires_own_session_and_same_origin() {
        let id = Identity {
            subject: "mine".into(),
            name: "pilot".into(),
            athens: false,
        };
        let mut request = Snapshot {
            account: "other".into(),
            name: "ignored".into(),
            revision: None,
            profile: Some(Profile::from_local(&Default::default())),
        };
        let mut h = HeaderMap::new();
        h.insert(header::ORIGIN, "https://kyss.bjoroy.me".parse().unwrap());
        h.insert("x-kyss-profile", "1".parse().unwrap());
        assert_eq!(
            change(&h, &id, request.clone(), false).unwrap_err(),
            Status::FORBIDDEN
        );
        request.account = id.subject.clone();
        assert!(change(&h, &id, request.clone(), false).is_ok());
        assert!(change(&h, &id, request.clone(), true).is_err());
        h.insert(header::ORIGIN, "https://example.org".parse().unwrap());
        assert_eq!(
            change(&h, &id, request, false).unwrap_err(),
            Status::FORBIDDEN
        );
    }
}
