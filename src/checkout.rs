//! One owner per workspace. A short-lived CLI process is not the owner.
//! The service publishes the transient checkout proof for local clients.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const IDLE: Duration = Duration::from_secs(300);

#[derive(Clone, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub label: String,
    pub binding: String,
}
impl Session {
    pub fn new(kind: &str, name: &str, id: &str) -> Result<Self> {
        if !matches!(kind, "hermes" | "codex" | "client")
            || id.is_empty()
            || name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err("invalid_session");
        }
        let binding = format!("{:x}", Sha256::digest(format!("{kind}\0{name}\0{id}")));
        Ok(Self {
            label: format!("{name} · {}", &binding[..8]),
            binding,
        })
    }
    pub fn current() -> Result<Self> {
        if let Some(id) = env::var_os("HERMES_SESSION_ID") {
            let id = id.to_str().ok_or("invalid_session")?;
            // Hermes can route multiple profiles through one launch process.
            // Its per-session stamp takes precedence over launcher defaults.
            let name = [
                "HERMES_SESSION_PROFILE",
                "HERMES_PROFILE_NAME",
                "HERMES_PROFILE",
            ]
            .into_iter()
            .filter_map(env::var_os)
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "Hermes".into())
            .into_string()
            .map_err(|_| "invalid_session")?;
            Self::new("hermes", &name, id)
        } else if let Some(id) =
            env::var_os("CODEX_THREAD_ID").or_else(|| env::var_os("CODEX_SESSION_ID"))
        {
            Self::new("codex", "Codex", id.to_str().ok_or("invalid_session")?)
        } else {
            // A generic shell variable must never merge independent managed sessions.
            let id = env::var_os("BDESK_SESSION_ID").ok_or("session_required")?;
            Self::new("client", "Agent", id.to_str().ok_or("invalid_session")?)
        }
    }
}

pub fn nonce() -> Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| "random_unavailable")?;
    Ok(format!("{:032x}", u128::from_ne_bytes(random)))
}

#[derive(Default)]
pub enum Control {
    #[default]
    Paused,
    Human,
    Agent {
        who: Session,
        proof: String,
        expires: Instant,
    },
}
impl Control {
    pub fn expire(&mut self, now: Instant) {
        if matches!(self,Self::Agent{expires,..} if now>=*expires) {
            self.pause()
        }
    }
    pub fn status(&mut self, now: Instant) -> Value {
        self.expire(now);
        match self {
            Self::Paused => json!({"owner":"paused"}),
            Self::Human => json!({"owner":"human"}),
            Self::Agent { who, expires, .. } => {
                json!({"owner":"agent","label":who.label,"idle_seconds_left":(*expires-now).as_secs()})
            }
        }
    }
    pub fn checkout(&mut self, who: &Session, now: Instant) -> Result<String> {
        self.expire(now);
        match self {
            Self::Paused => {
                let proof = nonce()?;
                *self = Self::Agent {
                    who: who.clone(),
                    proof: proof.clone(),
                    expires: now + IDLE,
                };
                Ok(proof)
            }
            Self::Human => Err("human_control"),
            Self::Agent { who: owner, .. } if owner == who => Err("already_checked_out"),
            Self::Agent { .. } => Err("busy"),
        }
    }
    pub fn validate(&mut self, client: &Session, token: &str, now: Instant) -> Result<()> {
        self.expire(now);
        match self {
            Self::Agent { who, .. } if who != client => Err("not_owner"),
            Self::Agent { proof, expires, .. } if proof == token => {
                *expires = now + IDLE;
                Ok(())
            }
            _ => Err("stale_checkout"),
        }
    }
    pub fn release(&mut self, who: &Session, proof: &str, now: Instant) -> Result<()> {
        self.validate(who, proof, now)?;
        self.pause();
        Ok(())
    }
    pub fn pause(&mut self) {
        *self = Self::Paused
    }
    pub fn takeover(&mut self) {
        *self = Self::Human
    }
}
