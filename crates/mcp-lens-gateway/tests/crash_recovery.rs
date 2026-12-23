#![cfg(unix)]

mod recovery_support;

use futures::future::join_all;
use recovery_support::{Fixture, Gateway, connect_read_only};
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{collections::BTreeSet, os::unix::process::ExitStatusExt, path::Path, time::Duration};
use tokio::time::{Instant, sleep, timeout};

const COMPLETED: usize = 50;
const HELD: usize = 50;
type CostRow = (String, String, String, i64);

async fn post(
    client: &reqwest::Client,
    base: &str,
    session: Option<&str>,
    payload: Value,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut request = client
        .post(format!("{base}/mcp/fixture"))
        .header("accept", "application/json, text/event-stream")
        .json(&payload);
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    request.send().await?.error_for_status()
}

async fn response_value(response: reqwest::Response) -> Option<Value> {
    let text = response.text().await.ok()?;
    serde_json::from_str(&text).ok().or_else(|| {
        text.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .find_map(|line| serde_json::from_str(line.trim()).ok())
    })
}

async fn initialize(client: &reqwest::Client, base: &str) -> String {
    let response = post(
        client,
        base,
        None,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"crash-recovery-test","version":"1"}
        }}),
    )
    .await
    .unwrap();
    let session = response.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        response_value(response).await.unwrap()["result"]["serverInfo"]["name"],
        "recovery-fixture"
    );
    post(
        client,
        base,
        Some(&session),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await
    .unwrap();
    session
}

fn call_payload(tool: &str, id: u32, subject: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
        "name":tool,"arguments":{"case":subject},"_meta":{"identity":{"subject":subject}}
    }})
}

async fn cost_rows(db: &Path) -> Vec<CostRow> {
    let mut conn = connect_read_only(db).await;
    let rows = sqlx::query_as::<_, CostRow>(
        "SELECT tool_call_id,caller_subject,status,cost_micro_cents FROM cost_events ORDER BY caller_subject",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();
    rows
}

async fn wait_committed(db: &Path) -> Vec<CostRow> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let rows = cost_rows(db).await;
        assert!(rows.len() <= COMPLETED, "unexpected cost rows");
        if rows.len() == COMPLETED {
            return rows;
        }
        assert!(Instant::now() < deadline, "successful costs not committed");
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sigkill_preserves_committed_costs_and_loses_only_unfinished_calls() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("crash.db");
    let fixture = Fixture::start().await;
    let mut gateway = Gateway::start(directory.path(), &db, &fixture).await;

    let sessions =
        join_all((0..COMPLETED).map(|_| initialize(&gateway.client, &gateway.base))).await;
    assert_eq!(sessions.iter().collect::<BTreeSet<_>>().len(), COMPLETED);

    join_all(sessions.iter().enumerate().map(|(index, session)| {
        let client = &gateway.client;
        let base = &gateway.base;
        async move {
            let subject = format!("completed-{index:02}");
            let response = post(
                client,
                base,
                Some(session),
                call_payload("echo", 2, &subject),
            )
            .await
            .unwrap();
            let response = response_value(response).await.unwrap();
            assert_eq!(response["id"], 2);
            assert_eq!(response["result"]["content"][0]["text"], subject);
        }
    }))
    .await;
    let committed = wait_committed(&db).await;
    let subjects: BTreeSet<_> = (0..COMPLETED)
        .map(|index| format!("completed-{index:02}"))
        .collect();
    assert_eq!(*fixture.state.completed.lock().unwrap(), subjects);
    assert_eq!(
        committed
            .iter()
            .map(|row| row.1.clone())
            .collect::<BTreeSet<_>>(),
        subjects
    );
    assert_eq!(
        committed
            .iter()
            .map(|row| &row.0)
            .collect::<BTreeSet<_>>()
            .len(),
        COMPLETED
    );
    assert!(committed.iter().all(|row| row.2 == "ok" && row.3 == 100000));

    let tasks: Vec<_> = sessions
        .into_iter()
        .enumerate()
        .map(|(index, session)| {
            let client = gateway.client.clone();
            let base = gateway.base.clone();
            tokio::spawn(async move {
                let subject = format!("held-{index:02}");
                match post(
                    &client,
                    &base,
                    Some(&session),
                    call_payload("hold", 3, &subject),
                )
                .await
                {
                    Ok(response) => response_value(response).await,
                    Err(_) => None,
                }
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if fixture.state.held.lock().unwrap().len() == HELD {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "not all held calls entered fixture"
        );
        sleep(Duration::from_millis(10)).await;
    }
    let held_subjects: BTreeSet<_> = (0..HELD).map(|index| format!("held-{index:02}")).collect();
    assert_eq!(*fixture.state.held.lock().unwrap(), held_subjects);
    assert!(tasks.iter().all(|task| !task.is_finished()));
    assert_eq!(cost_rows(&db).await, committed);

    let wal = db.with_file_name("crash.db-wal");
    assert!(
        std::fs::metadata(&wal).unwrap().len() > 0,
        "no live WAL to recover"
    );
    gateway.child.start_kill().unwrap();
    let exit = timeout(Duration::from_secs(10), gateway.child.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(exit.signal(), Some(9));
    fixture.state.release.send_replace(true);
    for response in timeout(Duration::from_secs(10), join_all(tasks))
        .await
        .unwrap()
    {
        let response = response.unwrap();
        assert!(response.is_none_or(|value| value.get("result").is_none()));
    }
    drop(gateway);

    let mut restarted = Gateway::start(directory.path(), &db, &fixture).await;
    assert_eq!(cost_rows(&db).await, committed);
    let mut conn = connect_read_only(&db).await;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    conn.close().await.unwrap();
    assert_eq!(COMPLETED + HELD - committed.len(), HELD);
    restarted.terminate().await;

    let mut conn = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&db))
        .await
        .unwrap();
    let (busy, log_frames, checkpointed): (i64, i64, i64) =
        sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!((busy, log_frames, checkpointed), (0, 0, 0));
    conn.close().await.unwrap();
    assert!(std::fs::metadata(&wal).map_or(true, |metadata| metadata.len() == 0));
    println!(
        "crash recovery: 100 planned, 50 committed preserved, 50 entered unfinished absent, integrity_check=ok, checkpoint=0 busy/0 remaining"
    );
}
