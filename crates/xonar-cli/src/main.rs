use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
use xonar_discovery::{Backend, Card, Control, Domain, Linux, Mock, Routing, capture, select};

const HELP: &str = "Xonar Studio • read-only audio diagnostics

Usage: xonarctl [cards | controls | routing | report] [--card ID] [--json] [--mock]

  cards       Discover ALSA cards, PCI identity, driver and PCM state
  controls    Enumerate all elements, including inactive ones; requires --card
  routing     Inspect PipeWire devices, profiles, routes, nodes and links
  report      Combine all sections (default)

--card accepts a kernel card ID (e.g. STX) or a current card index.
--json emits schema version 1. --mock uses the bundled offline STX snapshot.
Exit status: 0 complete, 1 diagnostic failure or partial result, 2 invalid arguments.";

struct Options {
    command: String,
    card: Option<String>,
    json: bool,
    mock: bool,
}

fn options(args: Vec<String>) -> Result<Options> {
    let mut command = None;
    let (mut card, mut json, mut mock) = (None, false, false);
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "cards" | "controls" | "routing" | "report" if command.is_none() => command = Some(arg),
            "--card" if card.is_none() => {
                let id = it.next().filter(|s| !s.is_empty() && !s.starts_with('-'));
                ensure!(id.is_some(), "--card requires a card ID or index");
                card = id;
            }
            "--json" => json = true,
            "--mock" => mock = true,
            _ => bail!("unexpected argument {arg:?}"),
        }
    }
    let command = command.unwrap_or_else(|| "report".into());
    ensure!(
        (command == "controls") == card.is_some(),
        "use --card with the controls command"
    );
    Ok(Options {
        command,
        card,
        json,
        mock,
    })
}

fn card_line(w: &mut dyn Write, c: &Card) -> io::Result<()> {
    writeln!(
        w,
        "[{}] {}  {}  {}  {}  subsystem {}{}",
        c.index,
        c.id,
        c.driver.as_deref().unwrap_or("unknown driver"),
        c.pci_slot.as_deref().unwrap_or("—"),
        c.pci_id.as_deref().unwrap_or("—"),
        c.subsystem_id.as_deref().unwrap_or("—"),
        if c.essence_stx {
            "  ASUS Essence STX"
        } else {
            ""
        }
    )?;
    if let Some(v) = &c.module_srcversion {
        writeln!(w, "  loaded module srcversion {v}")?;
    }
    for (k, v) in &c.antipop_parameters {
        writeln!(w, "  {k} = {v}")?;
    }
    for (k, v) in &c.pcm_hw_params {
        writeln!(w, "  {k}  {}", v.replace('\n', ", "))?;
    }
    Ok(())
}

fn control_line(w: &mut dyn Write, c: &Control) -> io::Result<()> {
    write!(
        w,
        "#{:<3} {} {}  [device {}, subdevice {}, index {}]",
        c.numid, c.interface, c.name, c.device, c.subdevice, c.index
    )?;
    if let Some(i) = &c.info {
        let range = match &i.domain {
            Domain::Boolean => "boolean off/on".into(),
            Domain::Integer { min, max, step } | Domain::Integer64 { min, max, step } => {
                format!("{min}..{max} (raw step {step})")
            }
            Domain::Enumerated { items } => items
                .iter()
                .enumerate()
                .map(|(n, s)| format!("{n}={s}"))
                .collect::<Vec<_>>()
                .join(", "),
            Domain::Bytes => "bytes 0..255".into(),
            Domain::Iec958 => "IEC958 channel status / subcode / digital subframe".into(),
            Domain::Unknown { code } => format!("unknown type {code}"),
        };
        write!(
            w,
            "\n  {}{}{} • {} value(s) • {range}",
            if i.readable { "r" } else { "-" },
            if i.writable { "w" } else { "-" },
            if i.inactive { " inactive" } else { "" },
            i.count
        )?;
    }
    if let Some(v) = &c.value {
        if let Some(status) = v.get("status") {
            write!(w, "\n  channel status {status}")?;
        } else {
            write!(w, "\n  current {v}")?;
        }
    }
    if let Some(db) = &c.db {
        write!(
            w,
            "\n  {:.2}..{:.2} dB",
            db.min_cdb as f64 / 100.,
            db.max_cdb as f64 / 100.
        )?;
        if let Some(s) = db.step_cdb {
            write!(w, ", step {:.2} dB", s as f64 / 100.)?;
        }
        write!(
            w,
            ", current {:?} dB",
            db.current_cdb
                .iter()
                .map(|x| *x as f64 / 100.)
                .collect::<Vec<_>>()
        )?;
    }
    for e in &c.errors {
        write!(w, "\n  unavailable: {e}")?;
    }
    writeln!(w)
}

fn route_line(w: &mut dyn Write, g: &Routing) -> io::Result<()> {
    writeln!(
        w,
        "PipeWire {} • WirePlumber {}",
        g.pipewire_version.as_deref().unwrap_or("unknown"),
        g.wireplumber_version.as_deref().unwrap_or("not observed")
    )?;
    for (k, v) in g.clock.iter().chain(g.defaults.iter()) {
        writeln!(w, "  {k} = {v}")?;
    }
    for d in &g.devices {
        writeln!(
            w,
            "{}  {}  ({})",
            d["id"], d["properties"]["device.name"], d["properties"]["device.bus-path"]
        )?;
        for k in ["Profile", "Route", "EnumProfile", "EnumRoute"] {
            let names = d["parameters"][k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["name"].as_str())
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(w, "  {k}: {names}")?;
        }
    }
    for n in &g.nodes {
        writeln!(
            w,
            "node {} {}  {}  {}",
            n["id"], n["properties"]["node.name"], n["properties"]["media.class"], n["state"]
        )?;
    }
    writeln!(
        w,
        "{} audio ports, {} audio links",
        g.ports.len(),
        g.links.len()
    )
}

fn print_json(w: &mut dyn Write, v: &Value) -> Result<()> {
    serde_json::to_writer_pretty(&mut *w, v)?;
    writeln!(w)?;
    Ok(())
}

fn run(opts: Options, w: &mut dyn Write) -> Result<bool> {
    let (b, source): (Box<dyn Backend>, _) = if opts.mock {
        (Box::new(Mock::example()?), "mock")
    } else {
        (Box::new(Linux), "live")
    };
    if !opts.json {
        writeln!(w, "Xonar Studio | {source}")?;
    }
    match opts.command.as_str() {
        "cards" => {
            let cards = b.cards()?;
            if opts.json {
                print_json(
                    w,
                    &json!({"schema_version":1,"source":source,"cards":cards}),
                )?;
            } else if cards.is_empty() {
                writeln!(w, "No ALSA cards found.")?;
            } else {
                for c in &cards {
                    card_line(w, c)?;
                }
            }
        }
        "controls" => {
            let cards = b.cards()?;
            let card = select(&cards, opts.card.as_deref().unwrap())?;
            let controls = b.controls(card)?;
            if opts.json {
                print_json(
                    w,
                    &json!({"schema_version":1,"source":source,"card":card,"controls":controls}),
                )?;
            } else {
                writeln!(w, "{} • {} ALSA controls", card.id, controls.len())?;
                for c in &controls {
                    control_line(w, c)?;
                }
            }
            return Ok(controls.iter().all(|c| c.errors.is_empty()));
        }
        "routing" => {
            let g = b.routing()?;
            if opts.json {
                print_json(w, &json!({"schema_version":1,"source":source,"routing":g}))?;
            } else {
                route_line(w, &g)?;
            }
        }
        _ => {
            let r = capture(b.as_ref(), source);
            if opts.json {
                print_json(w, &serde_json::to_value(&r)?)?;
            } else {
                writeln!(w, "Kernel {}", r.kernel.as_deref().unwrap_or("unknown"))?;
                for d in &r.devices {
                    card_line(w, &d.card)?;
                    writeln!(w, "  {} ALSA controls", d.controls.len())?;
                    if let Some(e) = &d.error {
                        writeln!(w, "  {e}")?;
                    }
                    for c in &d.controls {
                        for e in &c.errors {
                            writeln!(w, "  #{} {}: {e}", c.numid, c.name)?;
                        }
                    }
                }
                if let Some(g) = &r.routing {
                    route_line(w, g)?;
                }
                for e in &r.errors {
                    writeln!(w, "unavailable: {e}")?;
                }
            }
            return Ok(r.complete());
        }
    }
    Ok(true)
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args == ["--version"] {
        println!("xonarctl {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let opts = match options(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}\n{HELP}");
            return 2.into();
        }
    };
    let mut w = io::BufWriter::new(io::stdout().lock());
    match run(opts, &mut w).and_then(|ok| {
        w.flush()?;
        Ok(ok)
    }) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xonarctl: {e:#}");
            ExitCode::FAILURE
        }
    }
}
