//! Private stdio worker for one offline panel. The input fixture is an external
//! observation. All control writes and in-flight transactions exist in memory.
use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};
use xonar_discovery::{
    Mock,
    mock_controls::{GuardedMock, Request},
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    Refresh,
    Library {
        action: crate::profile_files::Action,
    },
    Request {
        revision: u64,
        generation: u64,
        slot: String,
        id: String,
        action: Request,
    },
    Step {
        revision: u64,
    },
    Cancel {
        generation: u64,
    },
}

struct Session {
    files: crate::profile_files::Files,
    fixture: Option<PathBuf>,
    input: Option<Result<Vec<u8>, String>>,
    device: Option<GuardedMock>,
    error: String,
    message: String,
    revision: u64,
    generation: u64,
}

impl Session {
    fn refresh(&mut self) {
        let Some(path) = &self.fixture else { return };
        let input = fs::read(path).map_err(|e| format!("Reading {}: {e}", path.display()));
        if self.input.as_ref() == Some(&input) {
            return;
        }
        let previous = self.input.replace(input).and_then(Result::ok);
        let input = self.input.as_ref().unwrap();
        if let (Some(old), Ok(new)) = (previous, input) {
            let parsed = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
            if parsed(&old).zip(parsed(new)).is_some_and(|(a, b)| a == b) {
                return;
            }
        }
        let interrupted = self.device.as_ref().is_some_and(|d| d.phase().is_some());
        let parsed = input
            .as_ref()
            .map_err(String::clone)
            .and_then(|bytes| Mock::from_json(bytes).map_err(|e| e.to_string()));
        self.device = match parsed {
            Ok(mock) => {
                self.error.clear();
                if let Some(mut previous) = self.device.take() {
                    previous.replace_observation(mock);
                    Some(previous)
                } else {
                    Some(GuardedMock::new(mock))
                }
            }
            Err(error) => {
                self.error = error;
                None
            }
        };
        self.message = if interrupted {
            "Transition stopped by an external change."
        } else if self.generation > 0 {
            "External mock status received."
        } else {
            ""
        }
        .into();
        self.revision += 1;
        self.generation += 1;
    }

    fn handle(&mut self, command: Command) -> Result<()> {
        self.refresh();
        if let Command::Library { action } = command {
            self.message = self.files.handle(action)?.into();
            return Ok(());
        }
        let Some(device) = &mut self.device else {
            return Ok(());
        };
        let message = match command {
            Command::Library { .. } | Command::Refresh => return Ok(()),
            Command::Step { revision } => {
                if revision != self.revision || device.phase().is_none() {
                    return Ok(());
                }
                device.step()
            }
            Command::Cancel { generation } => {
                if generation != self.generation || device.phase().is_none() {
                    return Ok(());
                }
                Ok(device.cancel())
            }
            Command::Request {
                revision,
                generation,
                slot,
                id,
                action,
            } => {
                if generation != self.generation
                    || (revision != self.revision && !matches!(action, Request::Mute(true)))
                {
                    bail!("Mock state changed. Review the current settings and try again.")
                }
                device.request(&slot, &id, action)
            }
        };
        // In particular, a failed readback has consumed the pending operation.
        self.revision += 1;
        self.message = message?.into();
        Ok(())
    }

    fn view(&self) -> Value {
        let mut choices = serde_json::Map::new();
        let snapshot = if let Some(device) = &self.device {
            let snapshot = xonar_panel::model(device.backend(), true);
            for card in snapshot["cards"].as_array().into_iter().flatten() {
                let slot = card["slot"].as_str().unwrap_or_default();
                let id = card["id"].as_str().unwrap_or_default();
                if let Ok(options) = device.choices(slot, id) {
                    choices.insert(slot.into(), options);
                }
            }
            snapshot
        } else {
            json!({"mock":true,"cards":[],"errors":[self.error]})
        };
        json!({"revision": self.revision, "generation":self.generation, "phase":self.device.as_ref().and_then(|d| d.phase()), "message":self.message,
            "profiles": self.files.profiles, "openedProfile": self.files.opened, "openedSaved": self.files.opened_saved, "choices":choices, "snapshot": snapshot})
    }
}

pub fn run(path: Option<&Path>) -> Result<()> {
    let mut session = Session {
        files: Default::default(),
        fixture: path.map(Path::to_owned),
        input: None,
        device: None,
        error: String::new(),
        message: String::new(),
        revision: 0,
        generation: 0,
    };
    if path.is_none() {
        session.device = Some(GuardedMock::new(Mock::example()?));
        session.generation = 1;
        session.revision = 1;
    }
    session.refresh();
    let stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    let mut lines = stdin.lines();
    loop {
        writeln!(stdout, "{}", session.view())?;
        stdout.flush()?;
        session.files.opened = None;
        let Some(line) = lines.next().transpose()? else {
            return Ok(());
        };
        if let Err(e) = serde_json::from_str(&line)
            .map_err(anyhow::Error::from)
            .and_then(|cmd| session.handle(cmd))
        {
            session.message = e.to_string();
        }
    }
}
