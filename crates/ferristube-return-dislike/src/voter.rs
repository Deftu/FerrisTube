use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::{Context, Error, Result, bail, ensure};
use rand::Rng;
use rand::distr::Alphanumeric;
use reqwest::header::USER_AGENT;
use reqwest::{Client, Error as RequestError, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::fs;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;

use crate::puzzle::Puzzle;
use crate::{CLIENT_NAME, SERVER, TIMEOUT};

const ID_LENGTH: usize = 36;
const PUZZLES: u32 = 3;

pub struct Voter {
    client: Client,
    file: PathBuf,
    // The random ID that votes are counted under. Held during a vote, so they go out one by one.
    id: Mutex<Option<String>>,
}

impl Voter {
    pub fn new(client: Client, file: PathBuf) -> Self {
        Self { client, file, id: Mutex::default() }
    }

    // 1 is a like, -1 a dislike, and 0 takes either back.
    pub async fn vote(&self, video_id: &str, value: i8) -> Result<()> {
        let mut id = self.id.lock().await;
        if id.is_none() {
            *id = self.saved_id().await?;
        }
        if let Some(known) = id.as_ref()
            && self.send(known, video_id, value).await?
        {
            return Ok(());
        }
        // There is none yet, or the service has forgotten it.
        *id = None;
        let new = self.register().await?;
        let is_taken = self.send(&new, video_id, value).await?;
        *id = Some(new);
        ensure!(is_taken, "the vote was refused");
        Ok(())
    }

    async fn saved_id(&self) -> Result<Option<String>> {
        match fs::read_to_string(&self.file).await {
            Ok(id) => Ok(Some(id).filter(|id| id.len() == ID_LENGTH)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context("reading the ID for votes"),
        }
    }

    async fn register(&self) -> Result<String> {
        let id: String = rand::rng().sample_iter(Alphanumeric).take(ID_LENGTH).map(char::from).collect();
        let address = format!("{SERVER}/puzzle/registration");
        for _ in 0..PUZZLES {
            let puzzle = read(self.ask(self.client.get(&address).query(&[("userId", &id)])).await?).await?;
            let Some(solution) = solve(puzzle).await? else { continue };
            let request = self.client.post(&address).query(&[("userId", &id)]).json(&json!({"solution": solution}));
            ensure!(read::<bool>(self.ask(request).await?).await?, "the ID for votes was refused");
            if let Some(folder) = self.file.parent() {
                fs::create_dir_all(folder).await?;
            }
            fs::write(&self.file, &id).await.context("saving the ID for votes")?;
            return Ok(id);
        }
        bail!("the puzzle has no solution")
    }

    // Returns whether the service still knows the ID.
    async fn send(&self, id: &str, video_id: &str, value: i8) -> Result<bool> {
        let post =
            |path: &str, body: Value| self.ask(self.client.post(format!("{SERVER}/interact/{path}")).json(&body));
        for _ in 0..PUZZLES {
            let vote = post("vote", json!({"userId": id, "videoId": video_id, "value": value})).await?;
            if vote.status() == StatusCode::UNAUTHORIZED {
                return Ok(false);
            }
            let Some(solution) = solve(read(vote).await?).await? else { continue };
            let body = json!({"solution": solution, "userId": id, "videoId": video_id});
            let confirmed = post("confirmVote", body).await?;
            if confirmed.status() == StatusCode::UNAUTHORIZED {
                return Ok(false);
            }
            ensure!(read::<bool>(confirmed).await?, "the vote wasn't counted");
            return Ok(true);
        }
        bail!("the puzzle has no solution")
    }

    async fn ask(&self, request: RequestBuilder) -> Result<Response> {
        let request = request.header(USER_AGENT, CLIENT_NAME).timeout(TIMEOUT);
        request.send().await.map_err(private).context("sending a vote")
    }
}

async fn solve(puzzle: Puzzle) -> Result<Option<String>> {
    spawn_blocking(move || puzzle.solve()).await?
}

async fn read<T: DeserializeOwned>(response: Response) -> Result<T> {
    let response = response.error_for_status().map_err(private).context("sending a vote")?;
    response.json().await.map_err(private).context("reading the answer to a vote")
}

// The address can hold the ID.
fn private(error: RequestError) -> Error {
    error.without_url().into()
}
