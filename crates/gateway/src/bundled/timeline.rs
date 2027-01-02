//! Explicit local CLI view. Both note pages and the skill graph come from
//! the same private owner connection. No remote or bot overrides are accepted.
use crate::client::GatewayClient;
use anyhow::{Context, Result, bail, ensure};
use mercury_gateway_core::owner::connect_skill_client;
use mercury_timeline_plugin::{Notes, Skills, timeline};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

pub(super) async fn handle(args: &[String], mut output: impl FnMut(String)) -> Result<bool> {
    let Some((group, rest)) = args.split_first() else {
        return Ok(false);
    };
    if group != "skills" {
        return Ok(false);
    }
    match rest.split_first() {
        Some((verb, args)) if verb == "timeline" => {
            output(run(args.iter().cloned()).await?);
            return Ok(true);
        }
        Some((verb, _)) if is_help(verb) => output(help()),
        None => output(help()),
        _ => {}
    }
    Ok(false)
}

fn is_help(arg: &str) -> bool {
    matches!(arg, "--help" | "-h")
}

fn help() -> String {
    let summary = mercury_engine::language::Language::detect().select(
        "Show a read-only page of skill history and current notes",
        "只读查看技能历史和当前笔记",
        "唯讀檢視技能歷程與目前的筆記",
    );
    format!(
        "mercury-gateway gateway skills timeline [--data-dir PATH] [--limit N] [--offset N] [--history-offset N] [--history-limit N] [--memory-offset N] [--user-offset N]\n  {summary}"
    )
}

#[derive(Default)]
struct Options {
    root: Option<PathBuf>,
    numbers: Map<String, Value>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self::default();
        while let Some(key) = args.next() {
            let value = args
                .next()
                .with_context(|| format!("{key} needs a value"))?;
            match key.as_str() {
                "--data-dir" => {
                    ensure!(
                        options.root.replace(value.into()).is_none(),
                        "Duplicate --data-dir"
                    );
                }
                "--limit" | "--offset" | "--history-offset" | "--history-limit"
                | "--memory-offset" | "--user-offset" => {
                    let n: usize = value
                        .parse()
                        .with_context(|| format!("Invalid value for {key}"))?;
                    if key.ends_with("limit") {
                        ensure!((1..=100).contains(&n), "Use a limit of 1 to 100");
                    }
                    let name = key[2..].replace('-', "_");
                    ensure!(
                        options.numbers.insert(name, json!(n)).is_none(),
                        "Duplicate {key}"
                    );
                }
                _ => bail!("Unknown timeline option. Use --help"),
            }
        }
        Ok(options)
    }

    fn requests(mut self) -> [Value; 3] {
        let mut notes = |target: &str| {
            let offset = self
                .numbers
                .remove(&format!("{target}_offset"))
                .unwrap_or(json!(0));
            let limit = self.numbers.get("limit").cloned().unwrap_or(json!(25));
            json!({"action":"list","target":target,"offset":offset,"limit":limit})
        };
        let memory = notes("memory");
        let user = notes("user");
        [memory, user, Value::Object(self.numbers)]
    }
}

async fn fetch(client: &GatewayClient, [memory, user, graph]: [Value; 3]) -> Result<Value> {
    let skills: Skills =
        serde_json::from_value(client.request("skill.learning.graph", graph).await?)?;
    let memory: Notes = serde_json::from_value(client.request("memory.notes", memory).await?)?;
    let user: Notes = serde_json::from_value(client.request("memory.notes", user).await?)?;
    Ok(timeline(skills, [memory, user]))
}

async fn run(args: impl Iterator<Item = String>) -> Result<String> {
    let mut args = args.peekable();
    if args.peek().is_some_and(|value| is_help(value)) {
        return Ok(help());
    }
    let mut options = Options::parse(args)?;
    let client = connect_skill_client(options.root.take()).await?;
    let result = fetch(&client, options.requests()).await;
    client.close();
    Ok(serde_json::to_string_pretty(&result?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_timeline_owns_its_help_and_errors() -> Result<()> {
        for (args, handled, shows_help) in [
            ("", false, false),
            ("admin timeline", false, false),
            ("skills", false, true),
            ("skills --help", false, true),
            ("skills graph", false, false),
            ("skills timeline -h", true, true),
        ] {
            let mut lines = Vec::new();
            let words: Vec<_> = args.split_whitespace().map(str::to_owned).collect();
            assert_eq!(
                handle(&words, |line| lines.push(line)).await?,
                handled,
                "{args}"
            );
            if shows_help {
                assert_eq!(lines.len(), 1, "{args}");
                assert!(lines[0].contains("skills timeline [--data-dir PATH]"));
            } else {
                assert!(lines.is_empty(), "{args}");
            }
        }
        let bad = ["skills", "timeline", "--bot", "remote"].map(str::to_owned);
        assert!(handle(&bad, |_| panic!("unexpected output")).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_disconnected_owner_cannot_be_reported_as_an_empty_timeline() {
        let options = Options::default();
        let error = fetch(&GatewayClient::default(), options.requests())
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<crate::client::ClientError>(),
            Some(crate::client::ClientError::NotConnected)
        ));
    }

    #[test]
    fn offsets_apply_only_to_their_own_sources() {
        let parse = |args: &str| Options::parse(args.split_whitespace().map(str::to_owned));
        let mut options = parse("--data-dir /profile --limit 20 --offset 3 --user-offset 7 --memory-offset 9 --history-limit 4 --history-offset 2").unwrap();
        assert_eq!(options.root.take(), Some(PathBuf::from("/profile")));
        assert_eq!(
            options.requests(),
            [
                json!({"action":"list","target":"memory","offset":9,"limit":20}),
                json!({"action":"list","target":"user","offset":7,"limit":20}),
                json!({"offset":3,"limit":20,"history_offset":2,"history_limit":4}),
            ]
        );
        assert_eq!(
            parse("").unwrap().requests()[0],
            json!({"action":"list","target":"memory","offset":0,"limit":25})
        );
        for args in [
            "--bot other",
            "--offset -1",
            "--limit 101",
            "--offset 1 --offset 2",
            "--history-limit 0",
            "--data-dir a --data-dir b",
            "--user-offset",
        ] {
            assert!(parse(args).is_err(), "{args}");
        }
    }
}
