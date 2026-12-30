//! Google's public Colab API (v1beta): which machines there are, power on, power off.
//! https://developers.google.com/colab/api/reference/rest

use crate::auth::Auth;
use crate::error::{Code, Error, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Machines with this prefix were started by Fragua.
pub const PREFIX: &str = "fragua-";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spec {
    pub variant: String,
    pub accelerator: String,
    pub shape: String,
}

impl Spec {
    pub fn high_memory(&self) -> bool {
        self.shape == "SHAPE_HIGHMEM"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub key: Spec,
    #[serde(default)]
    pub eligible: bool,
}

/// How to reach a machine. The token is a secret that lasts about an hour.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub url: String,
    pub token: String,
    #[serde(default)]
    pub expire_time: String,
}

impl Link {
    pub fn fresh(&self) -> bool {
        use time::{format_description::well_known::Rfc3339, OffsetDateTime};
        OffsetDateTime::parse(&self.expire_time, &Rfc3339)
            .is_ok_and(|t| t > OffsetDateTime::now_utc() + time::Duration::minutes(5))
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    /// `runtimes/{id}`
    pub name: String,
    pub runtime_spec: Spec,
    pub connection_info: Option<Link>,
}

impl Machine {
    pub fn ours(&self) -> bool {
        is_ours(&self.name)
    }
}

/// Whether Fragua started it. The others belong to the user's notebooks and are not touched.
pub fn is_ours(name: &str) -> bool {
    name.strip_prefix("runtimes/").is_some_and(|id| id.starts_with(PREFIX))
}

pub struct Colab {
    http: reqwest::Client,
    auth: Arc<Auth>,
    base: String,
    pub(crate) poll: Duration,
    pub(crate) patience: Duration,
}

impl Colab {
    pub fn new(http: reqwest::Client, auth: Arc<Auth>, base: Option<String>) -> Self {
        Self {
            http,
            auth,
            base: base.unwrap_or_else(|| "https://colaboratory.googleapis.com".into()),
            poll: Duration::from_secs(2),
            patience: Duration::from_secs(180),
        }
    }

    async fn call(&self, method: Method, path: &str, query: &[(&str, &str)], body: Option<Value>) -> Result<Value> {
        let deleting = method == Method::DELETE;
        let mut r = self
            .http
            .request(method, format!("{}/v1beta/{path}", self.base))
            .query(query)
            .bearer_auth(self.auth.access_token().await?)
            .timeout(Duration::from_secs(60));
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await?;
        let status = r.status().as_u16();
        if (200..300).contains(&status) {
            if deleting {
                return Ok(Value::Null);
            }
            let v: Value = r.json().await?;
            if !v.is_object() {
                return Err(Error::new(Code::Network, "unexpected Colab response"));
            }
            return Ok(v);
        }
        let v: Value = r.json().await.unwrap_or_default();
        Err(refusal(status, &v["error"]))
    }

    /// The plan Google sees, for example `SUBSCRIPTION_TIER_PRO`.
    pub async fn plan(&self) -> Result<String> {
        let v = self.call(Method::GET, "subscription", &[], None).await?;
        Ok(v["tier"].as_str().unwrap_or("").into())
    }

    pub async fn offers(&self) -> Result<Vec<Offer>> {
        let mut v = self.call(Method::GET, "runtimespecs", &[], None).await?;
        parse(v["runtimeSpecs"].take())
    }

    pub async fn machines(&self) -> Result<Vec<Machine>> {
        let mut v = self.call(Method::GET, "runtimes", &[], None).await?;
        parse(v["runtimes"].take())
    }

    pub async fn machine(&self, name: &str) -> Result<Machine> {
        let v = self.call(Method::GET, name, &[], None).await?;
        serde_json::from_value(v).map_err(|e| Error::new(Code::Network, e))
    }

    /// A successful DELETE can mean "accepted". Confirm absence with the runtime list.
    pub async fn power_off(&self, name: &str) -> Result<()> {
        if !is_ours(name) {
            return Err(Error::new(Code::BadInput, "not a Fragua machine"));
        }
        let mut last = String::new();
        for wait in [0, 1, 2] {
            if wait != 0 {
                tokio::time::sleep(self.poll * wait).await;
            }
            let check = async {
                // The request may have reached Google even if its answer was lost.
                let result = self.call(Method::DELETE, name, &[("allowMissing", "true")], None).await;
                let machines = self.machines().await?;
                if machines.iter().any(|m| m.name == name) {
                    result?;
                    return Err(Error::new(Code::ShutdownFailed, "runtime is still listed"));
                }
                Ok(())
            };
            match tokio::time::timeout(Duration::from_secs(30), Box::pin(check)).await {
                Ok(Ok(())) => return Ok(()),
                Ok(Err(e)) => last = e.to_string(),
                Err(_) => last = "shutdown verification timed out".into(),
            }
        }
        Err(Error::new(Code::ShutdownFailed, format!("{name}: {last}")))
    }

    /// Starts one machine. Whatever goes wrong, none is left running behind the user's back.
    pub(crate) async fn power_on(&self, id: &str, spec: &Spec, cancel: &CancellationToken) -> Result<Machine> {
        let name = format!("runtimes/{id}");
        let made = tokio::select! {
            r = tokio::time::timeout(self.patience, self.create(id, &name, spec)) =>
                r.unwrap_or_else(|_| Err(Error::new(Code::NoCapacity, "Colab did not hand out a machine in time"))),
            _ = cancel.cancelled() => Err(Error::new(Code::Cancelled, "cancelled")),
        };
        match made {
            Ok(m) => Ok(m),
            Err(e) => Err(Box::pin(self.abort_start(&name, e)).await),
        }
    }

    /// A cancelled start is only safe to dismiss once deletion has been confirmed.
    pub(crate) async fn abort_start(&self, name: &str, cause: Error) -> Error {
        match Box::pin(self.power_off(name)).await {
            Ok(()) => cause,
            Err(e) => Error::new(Code::ShutdownFailed, format!("{name}: {cause}; {e}")),
        }
    }

    async fn create(&self, id: &str, name: &str, spec: &Spec) -> Result<Machine> {
        // The same request id, sent again, is the same request and not a second machine.
        let once = uuid::Uuid::new_v4().to_string();
        let query = [("runtimeId", id), ("requestId", once.as_str())];
        let body = json!({ "runtimeSpec": spec });
        let mut op = Value::Null;
        for left in [2, 1, 0] {
            match self.call(Method::POST, "runtimes", &query, Some(body.clone())).await {
                Ok(v) => {
                    op = v;
                    break;
                }
                Err(e) if left > 0 && matches!(e.code, Code::Network | Code::Timeout) => {
                    tokio::time::sleep(self.poll).await
                }
                Err(e) => return Err(e),
            }
        }
        while op["done"] != true {
            tokio::time::sleep(self.poll).await;
            let path = op["name"].as_str().ok_or_else(|| Error::new(Code::Network, "operation without a name"))?;
            match self.call(Method::GET, path, &[], None).await {
                Ok(v) => op = v,
                Err(e) if matches!(e.code, Code::Network | Code::Timeout) => {}
                Err(e) => return Err(e),
            }
        }
        // 6 = ALREADY_EXISTS: a repeated request found the machine it had made.
        if op["error"].is_object() && op["error"]["code"] != 6 {
            return Err(refusal(0, &op["error"]));
        }
        self.machine(name).await
    }
}

fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<Vec<T>> {
    if v.is_null() {
        return Ok(vec![]);
    }
    serde_json::from_value(v).map_err(|e| Error::new(Code::Network, e))
}

fn refusal(status: u16, e: &Value) -> Error {
    let reason = e["details"].as_array().into_iter().flatten().find_map(|d| d["reason"].as_str()).unwrap_or("");
    let text: String = e["message"].as_str().unwrap_or("").chars().take(300).collect();
    // An operation carries gRPC codes; a plain answer carries HTTP ones.
    let code = match (reason, status, e["code"].as_i64().unwrap_or(0)) {
        ("TOO_MANY_ACTIVE_RUNTIMES", ..) => Code::TooManyMachines,
        ("QUOTA_EXCEEDED_USAGE_TIME", ..) => Code::NoUnits,
        ("SERVICE_DISABLED", ..) => Code::ApiDisabled,
        (_, 401, _) | (_, 0, 16) => Code::SignedOut,
        (_, 403, _) | (_, 0, 7) => Code::Forbidden,
        (_, 404, _) | (_, 0, 5) => Code::MachineGone,
        (_, 429, _) => Code::RateLimited,
        (_, 0, 4 | 8 | 9 | 14) => Code::NoCapacity,
        (_, 400, _) | (_, 0, 3) => Code::BadInput,
        _ => Code::Network,
    };
    Error::new(code, if reason.is_empty() { format!("HTTP {status}: {text}") } else { format!("{reason}: {text}") })
}
