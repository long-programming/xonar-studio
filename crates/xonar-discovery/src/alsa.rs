//! libasound control access. Discovery uses a read-only descriptor. Explicit
//! hardware edits lock, validate, write and read back on one short-lived handle.
use crate::{Control, DbScale, Domain, ElementInfo};
use alsa_sys as a;
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Value, json};
use std::{
    ffi::{CStr, CString, c_char, c_int},
    ptr,
};

fn check(rc: c_int) -> Result<()> {
    if rc < 0 {
        // ALSA owns the static, NUL-terminated error description.
        anyhow::bail!("{} ({rc})", unsafe { string(a::snd_strerror(rc)) });
    }
    Ok(())
}

unsafe fn string(s: *const c_char) -> String {
    // All callers use strings owned by a live ALSA object or a static name.
    if s.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

struct Handle(*mut a::snd_hctl_t);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            a::snd_hctl_close(self.0);
        }
    }
}

struct Buffer<T>(*mut T, unsafe extern "C" fn(*mut T));
impl<T> Buffer<T> {
    unsafe fn new(
        alloc: unsafe extern "C" fn(*mut *mut T) -> c_int,
        free: unsafe extern "C" fn(*mut T),
    ) -> Result<Self> {
        let mut p = ptr::null_mut();
        check(unsafe { alloc(&mut p) })?;
        Ok(Self(p, free))
    }
}
impl<T> Drop for Buffer<T> {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}

// Declared in alsa/control_plugin.h, outside the generated alsa-sys header set.
// Opening the hardware plugin directly avoids config expansion and its secondary
// control handle. The index is checked against the kernel ID on the open handle.
unsafe extern "C" {
    fn snd_ctl_hw_open(
        ctl: *mut *mut a::snd_ctl_t,
        name: *const c_char,
        card: c_int,
        mode: c_int,
    ) -> c_int;
}

fn open(card: &crate::Card, mode: c_int) -> Result<Handle> {
    let mut ctl = ptr::null_mut();
    let mut p = ptr::null_mut();
    unsafe {
        check(snd_ctl_hw_open(
            &mut ctl,
            c"hw".as_ptr(),
            card.index.try_into()?,
            mode,
        ))
        .with_context(|| format!("opening ALSA controls for {}", card.id))?;
        let rc = a::snd_hctl_open_ctl(&mut p, ctl);
        if rc < 0 {
            a::snd_ctl_close(ctl);
            return Err(anyhow!("allocating high-level ALSA handle ({rc})"));
        }
        let handle = Handle(p); // owns ctl from this point
        let identity = Buffer::new(a::snd_ctl_card_info_malloc, a::snd_ctl_card_info_free)?;
        check(a::snd_ctl_card_info(ctl, identity.0))?;
        ensure!(
            string(a::snd_ctl_card_info_get_id(identity.0)) == card.id,
            "card identity changed during discovery"
        );
        if mode == 0 {
            ensure!(
                string(a::snd_ctl_card_info_get_driver(identity.0)) == "AV200",
                "Unexpected ALSA card driver"
            );
        }
        check(a::snd_hctl_load(handle.0)).context("enumerating ALSA controls")?;
        Ok(handle)
    }
}

pub(crate) fn controls(card: &crate::Card) -> Result<Vec<Control>> {
    let handle = open(card, a::SND_CTL_READONLY as c_int)?;
    unsafe {
        let mut result = Vec::new();
        let mut elem = a::snd_hctl_first_elem(handle.0);
        while !elem.is_null() {
            result.push(inspect(handle.0, elem));
            elem = a::snd_hctl_elem_next(elem);
        }
        result.sort_by_key(|c| c.numid);
        Ok(result)
    }
}

pub(crate) struct Editor {
    handle: Handle,
}

pub(crate) fn open_editor(card: &crate::Card) -> Result<Editor> {
    Ok(Editor {
        handle: open(card, 0)?,
    })
}

impl Editor {
    fn element(&self, name: &str) -> Result<*mut a::snd_hctl_elem_t> {
        let name = CString::new(name)?;
        unsafe {
            let id = Buffer::new(a::snd_ctl_elem_id_malloc, a::snd_ctl_elem_id_free)?;
            a::snd_ctl_elem_id_set_interface(id.0, a::SND_CTL_ELEM_IFACE_MIXER);
            a::snd_ctl_elem_id_set_name(id.0, name.as_ptr());
            let elem = a::snd_hctl_find_elem(self.handle.0, id.0);
            ensure!(!elem.is_null(), "Mixer element {name:?} disappeared");
            Ok(elem)
        }
    }

    pub(crate) fn lock(&self, name: &str) -> Result<()> {
        let elem = self.element(name)?;
        unsafe {
            let id = Buffer::new(a::snd_ctl_elem_id_malloc, a::snd_ctl_elem_id_free)?;
            a::snd_hctl_elem_get_id(elem, id.0);
            // ALSA releases all locks if the handle closes, including on error or process exit.
            check(a::snd_ctl_elem_lock(a::snd_hctl_ctl(self.handle.0), id.0))
                .with_context(|| format!("Could not lock {name}"))
        }
    }

    pub(crate) fn inspect(&self, name: &str) -> Result<Control> {
        Ok(inspect(self.handle.0, self.element(name)?))
    }

    pub(crate) fn write(&self, name: &str, values: &[u32]) -> Result<()> {
        let elem = self.element(name)?;
        let info = info(elem)?;
        ensure!(
            info.writable
                && !info.inactive
                && values.len() <= 2
                && values.len() == info.count as usize,
            "Unexpected control shape"
        );
        unsafe {
            let b = Buffer::new(a::snd_ctl_elem_value_malloc, a::snd_ctl_elem_value_free)?;
            for (i, &v) in values.iter().enumerate() {
                let i = i as u32;
                match info.domain {
                    Domain::Boolean => {
                        a::snd_ctl_elem_value_set_boolean(b.0, i, i32::from(v != 0).into())
                    }
                    Domain::Enumerated { .. } => a::snd_ctl_elem_value_set_enumerated(b.0, i, v),
                    Domain::Integer { .. } => {
                        a::snd_ctl_elem_value_set_integer(b.0, i, i32::try_from(v)?.into())
                    }
                    _ => anyhow::bail!("Unsupported control type"),
                }
            }
            check(a::snd_hctl_elem_write(elem, b.0)).with_context(|| format!("Writing {name}"))
        }
    }
}

fn inspect(handle: *mut a::snd_hctl_t, elem: *mut a::snd_hctl_elem_t) -> Control {
    // The hctl keeps all IDs and their strings valid throughout this snapshot.
    let mut c = unsafe {
        Control {
            numid: a::snd_hctl_elem_get_numid(elem),
            interface: string(a::snd_ctl_elem_iface_name(a::snd_hctl_elem_get_interface(
                elem,
            ))),
            name: string(a::snd_hctl_elem_get_name(elem)),
            index: a::snd_hctl_elem_get_index(elem),
            device: a::snd_hctl_elem_get_device(elem),
            subdevice: a::snd_hctl_elem_get_subdevice(elem),
            info: None,
            value: None,
            tlv_words: None,
            db: None,
            errors: Vec::new(),
        }
    };
    let info = match info(elem) {
        Ok(i) => i,
        Err(e) => {
            c.errors.push(format!("info: {e:#}"));
            return c;
        }
    };
    if info.readable {
        match value(elem, &info) {
            Ok(v) => c.value = Some(v),
            Err(e) => c.errors.push(format!("value: {e:#}")),
        }
    }
    if info.tlv_readable {
        match tlv(elem) {
            Ok(words) => c.tlv_words = Some(words),
            Err(e) => c.errors.push(format!("TLV: {e:#}")),
        }
    }
    if let (Domain::Integer { .. }, Some(words)) = (&info.domain, &c.tlv_words) {
        match db_metadata(handle, elem, words, c.value.as_ref()) {
            Ok(db) => c.db = db,
            Err(e) => c.errors.push(format!("dB: {e:#}")),
        }
    }
    c.info = Some(info);
    c
}

fn info(elem: *mut a::snd_hctl_elem_t) -> Result<ElementInfo> {
    unsafe {
        let b = Buffer::new(a::snd_ctl_elem_info_malloc, a::snd_ctl_elem_info_free)?;
        let p = b.0;
        check(a::snd_hctl_elem_info(elem, p))?;
        let domain = match a::snd_ctl_elem_info_get_type(p) {
            a::SND_CTL_ELEM_TYPE_BOOLEAN => Domain::Boolean,
            a::SND_CTL_ELEM_TYPE_INTEGER => Domain::Integer {
                min: a::snd_ctl_elem_info_get_min(p) as i64,
                max: a::snd_ctl_elem_info_get_max(p) as i64,
                step: a::snd_ctl_elem_info_get_step(p) as i64,
            },
            a::SND_CTL_ELEM_TYPE_INTEGER64 => Domain::Integer64 {
                min: a::snd_ctl_elem_info_get_min64(p),
                max: a::snd_ctl_elem_info_get_max64(p),
                step: a::snd_ctl_elem_info_get_step64(p),
            },
            a::SND_CTL_ELEM_TYPE_ENUMERATED => {
                let mut items = Vec::new();
                for i in 0..a::snd_ctl_elem_info_get_items(p) {
                    a::snd_ctl_elem_info_set_item(p, i);
                    check(a::snd_hctl_elem_info(elem, p))?;
                    items.push(string(a::snd_ctl_elem_info_get_item_name(p)));
                }
                Domain::Enumerated { items }
            }
            a::SND_CTL_ELEM_TYPE_BYTES => Domain::Bytes,
            a::SND_CTL_ELEM_TYPE_IEC958 => Domain::Iec958,
            code => Domain::Unknown { code },
        };
        Ok(ElementInfo {
            count: a::snd_ctl_elem_info_get_count(p),
            domain,
            readable: a::snd_ctl_elem_info_is_readable(p) != 0,
            writable: a::snd_ctl_elem_info_is_writable(p) != 0,
            inactive: a::snd_ctl_elem_info_is_inactive(p) != 0,
            volatile: a::snd_ctl_elem_info_is_volatile(p) != 0,
            tlv_readable: a::snd_ctl_elem_info_is_tlv_readable(p) != 0,
            tlv_writable: a::snd_ctl_elem_info_is_tlv_writable(p) != 0,
            tlv_commandable: a::snd_ctl_elem_info_is_tlv_commandable(p) != 0,
        })
    }
}

fn value(elem: *mut a::snd_hctl_elem_t, info: &ElementInfo) -> Result<Value> {
    unsafe {
        let b = Buffer::new(a::snd_ctl_elem_value_malloc, a::snd_ctl_elem_value_free)?;
        check(a::snd_hctl_elem_read(elem, b.0))?;
        // Kernel UAPI union lengths, validated before indexing C arrays.
        let limit = match info.domain {
            Domain::Bytes => 512,
            Domain::Integer64 { .. } => 64,
            Domain::Iec958 => 1,
            Domain::Unknown { code } => anyhow::bail!("unhandled ALSA element type {code}"),
            _ => 128,
        };
        ensure!(info.count <= limit, "invalid value count {}", info.count);
        if matches!(info.domain, Domain::Iec958) {
            let mut iec: a::snd_aes_iec958_t = std::mem::zeroed();
            a::snd_ctl_elem_value_get_iec958(b.0, &mut iec);
            return Ok(
                json!({"status":iec.status, "subcode":iec.subcode.as_slice(), "dig_subframe":iec.dig_subframe}),
            );
        }
        let values = (0..info.count)
            .map(|i| match info.domain {
                Domain::Boolean => json!(a::snd_ctl_elem_value_get_boolean(b.0, i) != 0),
                Domain::Integer { .. } => json!(a::snd_ctl_elem_value_get_integer(b.0, i)),
                Domain::Integer64 { .. } => json!(a::snd_ctl_elem_value_get_integer64(b.0, i)),
                Domain::Enumerated { .. } => json!(a::snd_ctl_elem_value_get_enumerated(b.0, i)),
                Domain::Bytes => json!(a::snd_ctl_elem_value_get_byte(b.0, i)),
                _ => unreachable!(),
            })
            .collect();
        Ok(Value::Array(values))
    }
}

fn tlv(elem: *mut a::snd_hctl_elem_t) -> Result<Vec<u32>> {
    // The kernel limits control TLV payloads. Keep storage aligned for libasound.
    let mut words = vec![0u32; 32768];
    check(unsafe {
        a::snd_hctl_elem_tlv_read(elem, words.as_mut_ptr(), (words.len() * 4) as u32)
    })?;
    let length = 2 + (words[1] as usize).div_ceil(4);
    ensure!(length <= words.len(), "truncated TLV ({} bytes)", words[1]);
    words.truncate(length);
    Ok(words)
}

#[allow(
    clippy::useless_conversion,
    clippy::unnecessary_cast,
    reason = "ALSA C long differs in width on 32-bit Linux"
)]
fn db_metadata(
    handle: *mut a::snd_hctl_t,
    elem: *mut a::snd_hctl_elem_t,
    words: &[u32],
    current: Option<&Value>,
) -> Result<Option<DbScale>> {
    // Use ALSA's own converter for linear, ranged, and nested dB TLVs.
    unsafe {
        let id = Buffer::new(a::snd_ctl_elem_id_malloc, a::snd_ctl_elem_id_free)?;
        a::snd_hctl_elem_get_id(elem, id.0);
        let ctl = a::snd_hctl_ctl(handle);
        let (mut lo, mut hi) = (0, 0);
        let rc = a::snd_ctl_get_dB_range(ctl, id.0, &mut lo, &mut hi);
        if rc < 0 {
            if (1..=5).contains(&words[0]) {
                check(rc)?;
            }
            return Ok(None);
        }
        let scale = words[0] == a::SND_CTL_TLVT_DB_SCALE && words.len() >= 4;
        let mut gains = Vec::new();
        if let Some(Value::Array(values)) = current {
            for v in values {
                let raw = v.as_i64().ok_or_else(|| anyhow!("non-integer volume"))?;
                let mut gain = 0;
                check(a::snd_ctl_convert_to_dB(
                    ctl,
                    id.0,
                    raw.try_into()?,
                    &mut gain,
                ))?;
                gains.push(gain as i64);
            }
        }
        Ok(Some(DbScale {
            min_cdb: lo as i64,
            max_cdb: hi as i64,
            step_cdb: scale.then(|| words[3] & 0xffff),
            mute_at_min: scale.then(|| words[3] & 0x10000 != 0),
            current_cdb: gains,
        }))
    }
}
