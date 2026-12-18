//! Relief Panels: wall panels whose pattern follows a point you place. SolidCraft calls `execute`
//! with an entry's name, from plugin.json, and the values of its form as JSON. While the form is
//! open it calls `update_fields` for the figures shown under the fields.

mod facets;
mod fins;
mod panel;

wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use craft::plugin::{commands, control};
use exports::craft::plugin::{dialog_provider, entry};
use panel::{Error, Host, Layout, merged};
use serde_json::{Value, json};

/// The most facets, and points on fins' front edges, whose figures fit in a hint's budget.
const MAX_HINT_FACETS: usize = 1460;
const MAX_HINT_POINTS: usize = 19_200;

struct Plugin;

impl entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params = parse(&params)?;
        let mut app = App::default();
        let made = match entry.as_str() {
            "facets" | "facet-wall" => layout(&entry, &params).and_then(|layout| {
                let relief = facets::Plan::read(&params, layout)?.lattice()?;
                Ok((relief.build(&mut app)?, merged(layout.report(), relief.report())))
            }),
            "fins" | "fin-wall" => layout(&entry, &params).and_then(|layout| {
                let fins = fins::Plan::read(&params, layout)?.fins();
                Ok((fins.build(&mut app)?, merged(layout.report(), fins.report())))
            }),
            _ => return Err(no_entry(&entry)),
        };
        match made {
            Ok((bodies, mut report)) => {
                report["bodies"] = json!(bodies);
                Ok(report.to_string())
            }
            Err(error) => Err(app.refused.unwrap_or_else(|| plugin_error(error))),
        }
    }
}

impl dialog_provider::Guest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        let params = parse(&values)?;
        // Hints have a small budget: the figures of a large wall wait for its report.
        let hints = match entry.as_str() {
            "facets" | "facet-wall" => layout(&entry, &params).and_then(|layout| {
                let plan = facets::Plan::read(&params, layout)?;
                let hints = if plan.facets() > MAX_HINT_FACETS { plan.hints() } else { plan.lattice()?.hints() };
                Ok(if layout.upright() { merged(layout.hints(), hints) } else { hints })
            }),
            "fins" | "fin-wall" => layout(&entry, &params).and_then(|layout| {
                let plan = fins::Plan::read(&params, layout)?;
                let hints = if plan.points() > MAX_HINT_POINTS { plan.hints() } else { plan.fins().hints() };
                Ok(if layout.upright() { merged(layout.hints(), hints) } else { hints })
            }),
            _ => return Err(no_entry(&entry)),
        };
        // A value that cannot be built says why under its own field, before anyone presses Create.
        Ok(match hints {
            Ok(hints) => hints,
            Err(Error::Field(field, reason)) => json!({ field: {"hint": sentence(&reason)} }),
            Err(Error::Host(_)) => json!({}),
        }
        .to_string())
    }
}

/// The panels an entry makes: one, or a wall of them.
fn layout(entry: &str, params: &Value) -> panel::Result<Layout> {
    if entry.ends_with("-wall") { Layout::wall(params) } else { Layout::single(params) }
}

/// The open design. Keeps SolidCraft's own error when a command is refused.
#[derive(Default)]
struct App {
    refused: Option<PluginError>,
}

impl Host for App {
    fn run(&mut self, command: &str, params: Value) -> panel::Result<Value> {
        let reply = commands::run(command, &params.to_string()).map_err(|error| {
            self.refused = Some(error);
            Error::Host(format!("{command} was refused"))
        })?;
        serde_json::from_str(&reply).map_err(|e| Error::Host(format!("{command} gave no JSON reply: {e}")))
    }

    fn progress(&mut self, done: f64, step: &str) {
        control::progress(done as f32, step);
    }
}

fn parse(params: &str) -> Result<Value, PluginError> {
    serde_json::from_str(params).map_err(|e| PluginError::InvalidInput(FieldFailure { field: "params".into(), reason: e.to_string() }))
}

fn no_entry(entry: &str) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: "entry".into(), reason: format!("no entry `{entry}`") })
}

fn plugin_error(error: Error) -> PluginError {
    match error {
        Error::Field(field, reason) => PluginError::InvalidInput(FieldFailure { field: field.into(), reason }),
        Error::Host(reason) => PluginError::CommandFailed(CommandFailure { command: "relief-panels".into(), reason }),
    }
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

export!(Plugin);
