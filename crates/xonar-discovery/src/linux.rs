use crate::{Backend, Card, Control, Routing, alsa, routing};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, fs, io, path::Path};

pub struct Linux;

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path)
        .map(|s| s.trim().to_owned())
        .with_context(|| path.display().to_string())
}

fn optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s.trim().to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

fn pcm_params(card: &Path) -> Result<BTreeMap<String, String>> {
    let mut streams = BTreeMap::new();
    for entry in fs::read_dir(card)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("pcm") || !entry.file_type()?.is_dir() {
            continue;
        }
        for sub in fs::read_dir(entry.path())? {
            let sub = sub?;
            let subname = sub.file_name().to_string_lossy().into_owned();
            if subname.starts_with("sub") && sub.file_type()?.is_dir() {
                streams.insert(
                    format!("{name}/{subname}"),
                    read(&sub.path().join("hw_params"))?,
                );
            }
        }
    }
    Ok(streams)
}

fn discover(sound: &Path, modules: &Path, asound: &Path) -> Result<Vec<Card>> {
    let mut cards = Vec::new();
    let entries = match fs::read_dir(sound) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(cards),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(index) = name
            .strip_prefix("card")
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let path = entry.path();
        let id = read(&path.join("id"))?;
        let uevent = optional(&path.join("device/uevent"))?.unwrap_or_default();
        let fields: BTreeMap<_, _> = uevent.lines().filter_map(|s| s.split_once('=')).collect();
        let field = |k: &str| fields.get(k).map(|s| s.to_string());
        let pci_id = field("PCI_ID");
        let subsystem_id = field("PCI_SUBSYS_ID");
        let essence_stx =
            pci_id.as_deref() == Some("13F6:8788") && subsystem_id.as_deref() == Some("1043:835C");
        let driver = field("DRIVER");
        let module = path.join("device/driver/module");
        let module_srcversion = optional(&module.join("srcversion"))?;
        let mut antipop_parameters = BTreeMap::new();
        if essence_stx && driver.as_deref() == Some("snd_virtuoso") {
            for key in [
                "stx_relay_antipop",
                "stx_antipop_pre_ms",
                "stx_antipop_post_ms",
            ] {
                if let Some(value) = optional(&modules.join("snd_virtuoso/parameters").join(key))? {
                    antipop_parameters.insert(key.to_owned(), value);
                }
            }
        }
        let proc_card = asound.join(&name);
        let pcm_hw_params = if proc_card.try_exists()? {
            pcm_params(&proc_card)?
        } else {
            BTreeMap::new()
        };
        cards.push(Card {
            index,
            id,
            pci_slot: field("PCI_SLOT_NAME"),
            pci_id,
            subsystem_id,
            essence_stx,
            driver,
            module_srcversion,
            antipop_parameters,
            pcm_hw_params,
        });
    }
    cards.sort_by_key(|c| c.index);
    Ok(cards)
}

impl Backend for Linux {
    fn kernel(&self) -> Result<String> {
        read(Path::new("/proc/sys/kernel/osrelease"))
    }
    fn cards(&self) -> Result<Vec<Card>> {
        discover(
            Path::new("/sys/class/sound"),
            Path::new("/sys/module"),
            Path::new("/proc/asound"),
        )
    }
    fn controls(&self, card: &Card) -> Result<Vec<Control>> {
        alsa::controls(card)
    }
    fn routing(&self) -> Result<Routing> {
        routing::live()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn pci_subsystem_disambiguates_oxygen_cards_and_stock_driver() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("xonar-discovery-{}-{nonce}", std::process::id()));
        let sound = temp.join("sound");
        let modules = temp.join("module");
        let asound = temp.join("asound");
        assert!(discover(&sound, &modules, &asound).unwrap().is_empty());
        for (n, id, subsystem) in [(5, "STX", "1043:835C"), (2, "STXII", "1043:85F4")] {
            let p = sound.join(format!("card{n}"));
            fs::create_dir_all(p.join("device")).unwrap();
            fs::write(p.join("id"), id).unwrap();
            fs::write(
                p.join("device/uevent"),
                format!("DRIVER=snd_virtuoso\nPCI_ID=13F6:8788\nPCI_SUBSYS_ID={subsystem}\n"),
            )
            .unwrap();
        }
        let sub = asound.join("card5/pcm0p/sub0");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("hw_params"), "closed\n").unwrap();
        let cards = discover(&sound, &modules, &asound).unwrap();
        assert_eq!(
            cards.iter().map(|c| c.index).collect::<Vec<_>>(),
            vec![2, 5]
        );
        assert!(!cards[0].essence_stx);
        assert!(cards[1].essence_stx);
        assert!(cards[1].antipop_parameters.is_empty());
        assert_eq!(cards[1].pcm_hw_params["pcm0p/sub0"], "closed");
        let params = modules.join("snd_virtuoso/parameters");
        fs::create_dir_all(&params).unwrap();
        fs::write(params.join("stx_relay_antipop"), "N\n").unwrap();
        let cards = discover(&sound, &modules, &asound).unwrap();
        assert!(cards[0].antipop_parameters.is_empty());
        assert_eq!(cards[1].antipop_parameters["stx_relay_antipop"], "N");
        fs::remove_dir_all(temp).unwrap();
    }
}
