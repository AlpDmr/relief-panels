//! Relief Panels: wall panels whose pattern follows a point you place. SolidCraft calls `execute`
//! with an entry's name, from plugin.json, and the values of its form as JSON. While the form is
//! open it calls `update_fields` for the figures shown under the fields.

mod facets;
mod fins;
mod panel;

wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use craft::plugin::commands;
use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use exports::craft::plugin::{dialog_provider, entry};
use facets::Facets;
use fins::Fins;
use panel::{Error, Host};
use serde_json::{Value, json};

struct Plugin;

impl entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params = parse(&params)?;
        let mut app = App::default();
        let made = match entry.as_str() {
            "facets" => Facets::read(&params).and_then(|relief| Ok((relief.build(&mut app)?, relief.report()))),
            "fins" => Fins::read(&params).and_then(|fins| Ok((fins.build(&mut app)?, fins.report()))),
            _ => return Err(no_entry(&entry)),
        };
        match made {
            Ok((body, mut report)) => {
                report["body"] = json!(body);
                Ok(report.to_string())
            }
            Err(error) => Err(app.refused.unwrap_or_else(|| plugin_error(error))),
        }
    }
}

impl dialog_provider::Guest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        let params = parse(&values)?;
        let hints = match entry.as_str() {
            "facets" => Facets::read(&params).map(|relief| relief.hints()),
            "fins" => Fins::read(&params).map(|fins| fins.hints()),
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
