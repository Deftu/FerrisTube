// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, ensure};
use rquickjs::{Context, Ctx, Error, Runtime};
use serde_json::{Value, json};

const LIBRARY: &str = include_str!("../assets/yt.solver.lib.min.js");
const SOLVER: &str = include_str!("../assets/yt.solver.core.js");
// QuickJS has no `structuredClone`. The library only clones syntax trees, which are plain data.
const POLYFILL: &str = "globalThis.structuredClone ??= (x) => JSON.parse(JSON.stringify(x));";
const TIME_LIMIT: Duration = Duration::from_secs(60);

pub const STACK: usize = 64 << 20;

pub struct Engine {
    runtime: Runtime,
    context: Context,
}

impl Engine {
    // Must run on a thread with a stack of at least `STACK`.
    fn new() -> Result<Self> {
        let runtime = Runtime::new()?;
        runtime.set_max_stack_size(STACK * 3 / 4);
        let context = Context::full(&runtime)?;
        Ok(Self { runtime, context })
    }

    fn eval(&self, source: String) -> Result<String> {
        let deadline = Instant::now() + TIME_LIMIT;
        self.runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
        self.context.with(|context| context.eval::<String, _>(source).map_err(|error| explain(&context, error)))
    }

    pub fn load(solver: &str) -> Result<Self> {
        let engine = Self::new()?;
        let has_solver = engine.eval(format!(
            "var solve = {{n: null, sig: null}};\n(function (_result) {{\n{solver}\n}})(solve);\nString(Object.values(solve).some(Boolean))"
        ))?;
        ensure!(has_solver == "true", "the prepared player script is empty");
        Ok(engine)
    }

    pub fn solve(&self, kind: &str, challenge: &str) -> Result<String> {
        self.eval(format!("solve.{kind}({})", json!(challenge)))
            .with_context(|| format!("solving the {kind} challenge"))
    }
}

fn explain(context: &Ctx<'_>, error: Error) -> anyhow::Error {
    if !matches!(error, Error::Exception) {
        return error.into();
    }
    let thrown = context.catch();
    match thrown.as_exception() {
        Some(exception) => anyhow!("JavaScript: {exception}"),
        None => anyhow!("JavaScript threw a {}", thrown.type_name()),
    }
}

// Cuts YouTube's 2.5 MB player script down to its challenge functions.
pub fn extract_solver(player: &str) -> Result<String> {
    let input = json!({"type": "player", "player": player, "output_preprocessed": true, "requests": []});
    let output = Engine::new()?.eval(format!(
        "{POLYFILL}\n{LIBRARY}\nfunction require(name) {{ return lib.lib[name]; }}\n{SOLVER}\nJSON.stringify(jsc.default({input}))"
    ))?;
    let mut output: Value = serde_json::from_str(&output)?;
    match output["preprocessed_player"].take() {
        Value::String(solver) => Ok(solver),
        _ => Err(anyhow!("the solver doesn't understand this player version")),
    }
}

pub fn player_id(iframe_api: &str) -> Option<&str> {
    iframe_api.match_indices("player").find_map(|(at, word)| {
        let rest = iframe_api[at + word.len()..].trim_start_matches(['\\', '/']);
        let id = rest.get(..8)?;
        (id.bytes().all(|byte| byte.is_ascii_hexdigit()) && rest[8..].starts_with(['\\', '/'])).then_some(id)
    })
}

pub fn signature_timestamp(player: &str) -> Option<u32> {
    ["signatureTimestamp", "sts"].iter().find_map(|key| {
        player.match_indices(key).find_map(|(at, _)| {
            let rest = player[at + key.len()..].trim_start().strip_prefix(':')?.trim_start();
            let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
            (5..=8).contains(&digits.len()).then(|| digits.parse().ok()).flatten()
        })
    })
}
