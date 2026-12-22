//! App requests, votes and counts of searches that find nothing, for
//! rustyard.store. Addresses and device IDs are only ever stored as keyed
//! hashes. Requests, names, terms and addresses are never logged.

mod hash;
mod input;
mod limits;
mod store;

use futures_util::StreamExt;
use hash::Key;
use input::{Miss, NewRequest, Vote};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use store::{Asked, Listed, Statement, Tally};
use worker::wasm_bindgen::JsValue;
use worker::{
    Context, D1Database, D1Result, Env, Method, Request, Response, Result, ScheduleContext, ScheduledEvent, event,
};

const LIST: &str = "/votes/v1/requests";
const VOTE: &str = "/votes/v1/vote";
const MISSES: &str = "/votes/v1/misses";

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    answer(&mut req, &env, &path).await.or_else(|error| {
        worker::console_error!("votes: {error}");
        if path == MISSES {
            nothing()
        } else {
            refuse(503, "unavailable")
        }
    })
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let cleaned = async { run(&env.d1("DB")?, store::clean_up(&today())).await };
    if let Err(error) = cleaned.await {
        worker::console_error!("clean-up: {error}");
    }
}

async fn answer(req: &mut Request, env: &Env, path: &str) -> Result<Response> {
    let method = req.method();
    let known = matches!(
        (&method, path),
        (Method::Get, LIST) | (Method::Post, LIST | VOTE | MISSES) | (Method::Delete, VOTE)
    );
    if !known {
        return refuse(404, "not found");
    }
    let network = limits::network(req.headers().get("cf-connecting-ip")?.as_deref());
    if !env.rate_limiter("RATE_LIMITER")?.limit(network.clone()).await?.success {
        return if path == MISSES {
            nothing()
        } else {
            refuse(429, "too many calls")
        };
    }
    let db = env.d1("DB")?;
    if method == Method::Get {
        let requests: Vec<Listed> = run(&db, vec![store::listed()]).await?[0].results()?;
        let response = Response::from_json(&json!({ "requests": requests }))?;
        response.headers().set("cache-control", "public, max-age=60")?;
        return finished(response);
    }

    let site = env.var("SITE")?.to_string();
    let header = |name| req.headers().get(name);
    let allowed = input::from_the_site(&site, header("origin")?.as_deref(), header("content-type")?.as_deref());
    let body = if allowed { read_capped(req).await? } else { None };
    if path == MISSES {
        if let Some(Miss { term, kind }) = input::read(body.as_deref())
            && let Some(term) = rustyard_core::failed_search::countable(&term)
        {
            run(&db, store::miss(&today(), &term, kind)).await?;
        }
        return nothing();
    }
    if !allowed {
        return refuse(403, "not allowed");
    }

    let Some(key) = env.secret("VOTE_KEY").ok().and_then(|s| Key::new(s.to_string())) else {
        return refuse(503, "unavailable");
    };
    let day = today();
    let voter = Voter {
        network: key.network(&day, &network),
        day,
        key,
    };
    if path == LIST {
        return ask(&db, &voter, body.as_deref()).await;
    }
    let Some(Vote { request, device }) = input::read(body.as_deref()) else {
        return refuse(400, "bad request");
    };
    let Some(device) = input::device(&device) else {
        return refuse(400, "bad request");
    };
    match method {
        Method::Delete => {
            let batch = store::take_back(request, &voter.key.device(request, &device));
            match last::<Tally>(&run(&db, batch).await?)? {
                Some(t) => say(json!({ "votes": t.votes, "voted": t.voted, "limited": false })),
                None => refuse(404, "not found"),
            }
        }
        _ => match voter.vote(&db, request, &device).await? {
            Some(tally) => say(tally),
            None => refuse(404, "not found"),
        },
    }
}

struct Voter {
    key: Key,
    day: String,
    network: String,
}

impl Voter {
    /// `None` when there is no such request.
    async fn vote(&self, db: &D1Database, request: u32, device: &str) -> Result<Option<Value>> {
        let batch = store::vote(&self.day, &self.network, request, &self.key.device(request, device));
        let tally = last::<Tally>(&run(db, batch).await?)?;
        Ok(tally.map(|t| json!({ "votes": t.votes, "voted": t.voted, "limited": !t.voted })))
    }
}

/// Makes the request, or finds the one with that name, and votes for it. The
/// two steps are two transactions, since the device's hash needs the id: if
/// the second fails, asking again finds the request and votes.
async fn ask(db: &D1Database, voter: &Voter, body: Option<&[u8]>) -> Result<Response> {
    let Some(NewRequest { name, device }) = input::read(body) else {
        return refuse(400, "bad request");
    };
    let Some(device) = input::device(&device) else {
        return refuse(400, "bad request");
    };
    let Some((name, key)) = input::name(&name) else {
        return refuse(422, "bad name");
    };
    let batch = store::ask(&voter.day, &voter.network, &name, &key);
    let asked: Asked = last(&run(db, batch).await?)?.ok_or("no answer")?;
    let status = asked.status.as_deref().unwrap_or_default();
    let Some(id) = asked.id else {
        return if asked.full() {
            refuse(503, "full")
        } else {
            say(json!({ "votes": 0, "voted": false, "limited": true }))
        };
    };
    if status == "rejected" {
        return refuse(409, "declined");
    }
    let Some(mut answer) = voter.vote(db, id, &device).await? else {
        return refuse(404, "not found");
    };
    answer["id"] = json!(id);
    answer["listed"] = json!(status == "approved");
    say(answer)
}

async fn run(db: &D1Database, batch: Vec<Statement>) -> Result<Vec<D1Result>> {
    let mut prepared = Vec::with_capacity(batch.len());
    for s in batch {
        let values: Vec<JsValue> = s
            .values
            .iter()
            .map(|v| match v {
                store::Value::Text(t) => JsValue::from_str(t),
                store::Value::Number(n) => JsValue::from_f64((*n).into()),
            })
            .collect();
        prepared.push(db.prepare(s.sql).bind(&values)?);
    }
    db.batch(prepared).await
}

/// The first row of the last statement.
fn last<T: DeserializeOwned>(results: &[D1Result]) -> Result<Option<T>> {
    let rows = results.last().map(|r| r.results()).transpose()?;
    Ok(rows.and_then(|rows| rows.into_iter().next()))
}

/// The day in UTC, as `2026-12-22`.
fn today() -> String {
    let now = String::from(worker::js_sys::Date::new_0().to_iso_string());
    now[..10].to_string()
}

/// The request body, or `None` when it is over the cap, declared or not, so
/// a large one is never held in memory.
async fn read_capped(req: &mut Request) -> Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    let mut stream = req.stream()?;
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
        if body.len() > limits::MAX_BODY {
            return Ok(None);
        }
    }
    Ok(Some(body))
}

fn say(answer: Value) -> Result<Response> {
    finished(Response::from_json(&answer)?)
}

fn refuse(status: u16, error: &str) -> Result<Response> {
    finished(Response::from_json(&json!({ "error": error }))?.with_status(status))
}

fn nothing() -> Result<Response> {
    finished(Response::empty()?.with_status(204))
}

fn finished(response: Response) -> Result<Response> {
    let headers = response.headers();
    if !headers.has("cache-control")? {
        headers.set("cache-control", "no-store")?;
    }
    headers.set("x-content-type-options", "nosniff")?;
    Ok(response)
}
