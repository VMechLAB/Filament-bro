use axum::{
    extract::{Path, Query, Request, State},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Form, Json, Router,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

type Db = Arc<Mutex<Connection>>;
type Fail = (StatusCode, String);
const MATERIALS: [&str; 6] = ["PLA", "PLA+", "PETG", "ABS", "ASA", "TPU"];
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY);
CREATE TABLE IF NOT EXISTS brands(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS filaments(id INTEGER PRIMARY KEY, brand_id INTEGER NOT NULL REFERENCES brands(id),
 name TEXT NOT NULL, material TEXT NOT NULL, color TEXT NOT NULL, diameter_mm REAL NOT NULL,
 nozzle_min_c REAL, nozzle_max_c REAL, source_url TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY, filament_id INTEGER NOT NULL REFERENCES filaments(id) ON DELETE CASCADE,
 name TEXT NOT NULL, nozzle_c REAL, bed_c REAL, fan_percent REAL, speed_mm_s REAL, notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS drying(id INTEGER PRIMARY KEY, filament_id INTEGER NOT NULL REFERENCES filaments(id) ON DELETE CASCADE,
 dried_at TEXT NOT NULL, temperature_c REAL NOT NULL, hours REAL NOT NULL, notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS test_results(id INTEGER PRIMARY KEY, filament_id INTEGER NOT NULL REFERENCES filaments(id) ON DELETE CASCADE,
 tested_at TEXT NOT NULL, nozzle_c REAL, bed_c REAL, speed_mm_s REAL, result TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS printers(id INTEGER PRIMARY KEY, name TEXT NOT NULL, manufacturer TEXT NOT NULL DEFAULT '',
 model TEXT NOT NULL, revision TEXT NOT NULL DEFAULT '', hotend TEXT NOT NULL DEFAULT '', extruder TEXT NOT NULL DEFAULT '',
 nozzle_type TEXT NOT NULL DEFAULT '', nozzle_diameter_mm REAL, bed_surface TEXT NOT NULL DEFAULT '',
 firmware TEXT NOT NULL DEFAULT '', firmware_version TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS spools(id INTEGER PRIMARY KEY, filament_id INTEGER NOT NULL REFERENCES filaments(id) ON DELETE CASCADE,
 name TEXT NOT NULL, purchase_date TEXT NOT NULL DEFAULT '', purchase_price REAL, currency TEXT NOT NULL DEFAULT '',
 seller TEXT NOT NULL DEFAULT '', lot_number TEXT NOT NULL DEFAULT '', initial_weight_g REAL NOT NULL,
 empty_spool_weight_g REAL, remaining_weight_g REAL, storage_location TEXT NOT NULL DEFAULT '',
 opened_date TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'sealed', label_id TEXT NOT NULL DEFAULT '',
 notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS spool_events(id INTEGER PRIMARY KEY, spool_id INTEGER NOT NULL REFERENCES spools(id) ON DELETE CASCADE,
 event_type TEXT NOT NULL, recorded_at TEXT NOT NULL, value_g REAL, notes TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS print_records(id INTEGER PRIMARY KEY, name TEXT NOT NULL, printer_id INTEGER REFERENCES printers(id),
 spool_id INTEGER REFERENCES spools(id), profile_id INTEGER REFERENCES profiles(id), printed_at TEXT NOT NULL,
 duration_minutes REAL, slicer TEXT NOT NULL DEFAULT '', slicer_version TEXT NOT NULL DEFAULT '',
 estimated_usage_g REAL, actual_usage_g REAL, result TEXT NOT NULL, failure_category TEXT NOT NULL DEFAULT '',
 notes TEXT NOT NULL DEFAULT '');
";

#[derive(Clone, Serialize, Deserialize)]
struct Filament {
    id: i64,
    brand: String,
    name: String,
    material: String,
    color: String,
    diameter_mm: f64,
    nozzle_min_c: Option<f64>,
    nozzle_max_c: Option<f64>,
    source_url: String,
    archived: bool,
}
#[derive(Serialize)]
struct Profile {
    id: i64,
    filament_id: i64,
    name: String,
    nozzle_c: Option<f64>,
    bed_c: Option<f64>,
    fan_percent: Option<f64>,
    speed_mm_s: Option<f64>,
    notes: String,
}
#[derive(Serialize)]
struct Drying {
    id: i64,
    filament_id: i64,
    dried_at: String,
    temperature_c: f64,
    hours: f64,
    notes: String,
}
#[derive(Serialize)]
struct TestResult {
    id: i64,
    filament_id: i64,
    tested_at: String,
    nozzle_c: Option<f64>,
    bed_c: Option<f64>,
    speed_mm_s: Option<f64>,
    result: String,
    notes: String,
}
#[derive(Serialize)]
struct Printer {
    id: i64,
    name: String,
    manufacturer: String,
    model: String,
    revision: String,
    hotend: String,
    extruder: String,
    nozzle_type: String,
    nozzle_diameter_mm: Option<f64>,
    bed_surface: String,
    firmware: String,
    firmware_version: String,
    notes: String,
}
#[derive(Serialize)]
struct Spool {
    id: i64,
    filament_id: i64,
    name: String,
    purchase_date: String,
    purchase_price: Option<f64>,
    currency: String,
    seller: String,
    lot_number: String,
    initial_weight_g: f64,
    empty_spool_weight_g: Option<f64>,
    remaining_weight_g: Option<f64>,
    storage_location: String,
    opened_date: String,
    status: String,
    label_id: String,
    notes: String,
}
#[derive(Serialize)]
struct SpoolEvent {
    id: i64,
    spool_id: i64,
    event_type: String,
    recorded_at: String,
    value_g: Option<f64>,
    notes: String,
}
#[derive(Serialize)]
struct PrintRecord {
    id: i64,
    name: String,
    printer_id: Option<i64>,
    spool_id: Option<i64>,
    profile_id: Option<i64>,
    printed_at: String,
    duration_minutes: Option<f64>,
    slicer: String,
    slicer_version: String,
    estimated_usage_g: Option<f64>,
    actual_usage_g: Option<f64>,
    result: String,
    failure_category: String,
    notes: String,
}
#[derive(Serialize)]
struct ExportData {
    format: &'static str,
    schema_version: i64,
    filaments: Vec<Filament>,
    profiles: Vec<Profile>,
    drying: Vec<Drying>,
    test_results: Vec<TestResult>,
    printers: Vec<Printer>,
    spools: Vec<Spool>,
    spool_events: Vec<SpoolEvent>,
    print_records: Vec<PrintRecord>,
}

#[derive(Deserialize)]
struct NewBrand {
    name: String,
}
#[derive(Deserialize)]
struct FilamentForm {
    brand_id: i64,
    name: String,
    material: String,
    color: String,
    diameter_mm: String,
    nozzle_min_c: String,
    nozzle_max_c: String,
    source_url: String,
}
#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
    #[serde(default)]
    material: String,
    #[serde(default)]
    archived: bool,
}
#[derive(Deserialize)]
struct ProfileForm {
    filament_id: i64,
    name: String,
    nozzle_c: String,
    bed_c: String,
    fan_percent: String,
    speed_mm_s: String,
    notes: String,
}
#[derive(Deserialize)]
struct DryingForm {
    filament_id: i64,
    temperature_c: String,
    hours: String,
    notes: String,
}
#[derive(Deserialize)]
struct TestForm {
    filament_id: i64,
    nozzle_c: String,
    bed_c: String,
    speed_mm_s: String,
    result: String,
    notes: String,
}
#[derive(Deserialize)]
struct ImportForm {
    json: String,
}
#[derive(Deserialize)]
struct PrinterForm {
    name: String,
    manufacturer: String,
    model: String,
    revision: String,
    hotend: String,
    extruder: String,
    nozzle_type: String,
    nozzle_diameter_mm: String,
    bed_surface: String,
    firmware: String,
    firmware_version: String,
    notes: String,
}
#[derive(Deserialize)]
struct SpoolForm {
    filament_id: i64,
    name: String,
    purchase_date: String,
    purchase_price: String,
    currency: String,
    seller: String,
    lot_number: String,
    initial_weight_g: String,
    empty_spool_weight_g: String,
    remaining_weight_g: String,
    storage_location: String,
    opened_date: String,
    status: String,
    label_id: String,
    notes: String,
}
#[derive(Deserialize)]
struct PrintForm {
    name: String,
    printer_id: String,
    spool_id: String,
    profile_id: String,
    duration_minutes: String,
    slicer: String,
    slicer_version: String,
    estimated_usage_g: String,
    actual_usage_g: String,
    result: String,
    failure_category: String,
    notes: String,
}
#[derive(Deserialize)]
struct SpoolEventForm {
    spool_id: i64,
    event_type: String,
    value_g: String,
    notes: String,
}

fn bad(message: &str) -> Fail {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        format!("{message} Please correct the form and try again."),
    )
}
fn db_err(error: rusqlite::Error) -> Fail {
    eprintln!("database: {error}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "The database could not complete that operation.".into(),
    )
}
fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{secs}")
}
fn optional_number(value: &str) -> Result<Option<f64>, Fail> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse()
        .map(Some)
        .map_err(|_| bad("Enter a valid number."))
}
fn optional_id(value: &str) -> Option<i64> {
    value.trim().parse().ok()
}
fn required_number(value: &str, label: &str) -> Result<f64, Fail> {
    value
        .trim()
        .parse()
        .map_err(|_| bad(&format!("{label} must be a number.")))
}
fn temps(min: &str, max: &str) -> Result<Option<(f64, f64)>, Fail> {
    if min.trim().is_empty() && max.trim().is_empty() {
        return Ok(None);
    }
    match (min.trim().parse::<f64>(), max.trim().parse::<f64>()) {
        (Ok(a), Ok(b))
            if (150.0..=500.0).contains(&a) && (150.0..=500.0).contains(&b) && a <= b =>
        {
            Ok(Some((a, b)))
        }
        _ => Err(bad(
            "Enter both temperatures from 150 to 500 °C, lowest first.",
        )),
    }
}
fn initialize(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    if !c
        .prepare("PRAGMA table_info(filaments)")?
        .column_names()
        .is_empty()
    {
        let has_archived = c
            .prepare("PRAGMA table_info(filaments)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .contains(&"archived".to_string());
        if !has_archived {
            c.execute_batch(
                "ALTER TABLE filaments ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
    }
    c.execute(
        "INSERT OR IGNORE INTO schema_migrations(version) VALUES(1)",
        [],
    )?;
    Ok(())
}
fn load(
    c: &Connection,
    q: &str,
    material: &str,
    include_archived: bool,
) -> rusqlite::Result<Vec<Filament>> {
    let mut s = c.prepare(
        "SELECT f.id,b.name,f.name,f.material,f.color,f.diameter_mm,f.nozzle_min_c,f.nozzle_max_c,f.source_url,f.archived
         FROM filaments f JOIN brands b ON b.id=f.brand_id
         WHERE instr(lower(b.name||' '||f.name||' '||f.material||' '||f.color), lower(?1))>0
         AND (?2='' OR f.material=?2) AND (?3=1 OR f.archived=0)
         ORDER BY f.archived,b.name,f.name",
    )?;
    let rows = s.query_map(params![q, material, include_archived], |r| {
        Ok(Filament {
            id: r.get(0)?,
            brand: r.get(1)?,
            name: r.get(2)?,
            material: r.get(3)?,
            color: r.get(4)?,
            diameter_mm: r.get(5)?,
            nozzle_min_c: r.get(6)?,
            nozzle_max_c: r.get(7)?,
            source_url: r.get(8)?,
            archived: r.get::<_, i64>(9)? != 0,
        })
    })?;
    rows.collect()
}
fn range(f: &Filament) -> String {
    match (f.nozzle_min_c, f.nozzle_max_c) {
        (Some(a), Some(b)) => format!("<div class=\"range\"><span style=\"--start:{:.1}%;--width:{:.1}%\"></span></div><small>{a}–{b} °C</small>",
            (a - 150.0) / 3.5, ((b - a) / 3.5).max(0.8)),
        _ => "<small class=\"muted\">No nozzle range</small>".into(),
    }
}
fn action_form(action: &str, label: &str, extra: &str, class: &str) -> String {
    format!("<form method=\"post\" action=\"{action}\" class=\"inline\">{extra}<button class=\"{class}\" type=\"submit\">{label}</button></form>")
}
fn row(f: &Filament) -> String {
    let source = if f.source_url.is_empty() {
        "<span class=\"muted\">No manufacturer source</span>".into()
    } else {
        format!("<a class=\"source\" href=\"{}\" rel=\"noreferrer noopener\" target=\"_blank\">Manufacturer source <span>↗</span></a>", esc(&f.source_url))
    };
    let status = if f.archived {
        "<span class=\"badge muted-badge\">Archived</span>"
    } else {
        "<span class=\"badge\">Active</span>"
    };
    let toggle = if f.archived {
        action_form(
            &format!("/filaments/{}/restore", f.id),
            "Restore",
            "",
            "secondary",
        )
    } else {
        action_form(
            &format!("/filaments/{}/archive", f.id),
            "Archive",
            "",
            "secondary",
        )
    };
    let edit = format!("<details class=\"edit\"><summary>Edit</summary><form method=\"post\" action=\"/filaments/{}\" class=\"grid edit-form\">
        <input type=\"hidden\" name=\"brand_id\" value=\"0\">
        <label>Product name<input name=\"name\" value=\"{}\" required></label>
        <label>Material<select name=\"material\">{}</select></label>
        <label>Color<input name=\"color\" value=\"{}\" required></label>
        <label>Diameter<select name=\"diameter_mm\">{}</select></label>
        <label>Nozzle min<input name=\"nozzle_min_c\" value=\"{}\" type=\"number\" min=\"150\" max=\"500\" step=\"any\"></label>
        <label>Nozzle max<input name=\"nozzle_max_c\" value=\"{}\" type=\"number\" min=\"150\" max=\"500\" step=\"any\"></label>
        <label class=\"span-2\">Manufacturer link<input name=\"source_url\" value=\"{}\" type=\"url\"></label>
        <input type=\"hidden\" name=\"existing_brand_id\" value=\"{}\">
        <button class=\"primary span-2\">Save changes</button></form></details>",
        f.id, esc(&f.name), MATERIALS.iter().map(|m| format!("<option{}>{m}</option>", if m==&f.material {" selected"} else {""})).collect::<String>(),
        esc(&f.color), ["1.75","2.85"].iter().map(|d| format!("<option{}>{d}</option>", if d.parse::<f64>().unwrap()==f.diameter_mm {" selected"} else {""})).collect::<String>(),
        f.nozzle_min_c.map(|v| v.to_string()).unwrap_or_default(), f.nozzle_max_c.map(|v| v.to_string()).unwrap_or_default(),
        esc(&f.source_url), f.id);
    format!("<article class=\"filament-card{}\">
        <div class=\"card-top\"><div><span class=\"eyebrow\">{} · {} mm</span><h3>{} <span>{}</span></h3></div>{status}</div>
        <div class=\"swatch\" data-color=\"{}\"></div><div class=\"spec\"><div>{}</div><div>{source}</div></div>
        <div class=\"manage\">{toggle}{edit} {}</div></article>",
        if f.archived {" archived"} else {""}, esc(&f.brand), f.diameter_mm, esc(&f.brand), esc(&f.name),
        esc(&f.color), range(f), action_form(&format!("/filaments/{}/delete", f.id), "Delete", "", "danger"))
}

async fn home(State(db): State<Db>, Query(search): Query<Search>) -> Result<Html<String>, Fail> {
    let c = db.lock().unwrap();
    let filaments =
        load(&c, search.q.trim(), search.material.trim(), search.archived).map_err(db_err)?;
    let mut st = c
        .prepare("SELECT id,name FROM brands ORDER BY name")
        .map_err(db_err)?;
    let brands: String = st
        .query_map([], |r| {
            Ok(format!(
                "<option value={}>{}</option>",
                r.get::<_, i64>(0)?,
                esc(&r.get::<_, String>(1)?)
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>())
        .map_err(db_err)?;
    let spool_events = c.prepare("SELECT s.name,e.event_type,e.recorded_at,e.value_g,e.notes FROM spool_events e JOIN spools s ON s.id=e.spool_id ORDER BY e.id DESC LIMIT 12").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(1)?), esc(&r.get::<_, String>(2)?),
            r.get::<_, Option<f64>>(3)?.map(|v|format!("{v} g")).unwrap_or_else(||"—".into()),
            esc(&r.get::<_, String>(4)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let print_history = c.prepare("SELECT p.name,pr.name,s.name,p.printed_at,p.duration_minutes,p.slicer,p.estimated_usage_g,p.actual_usage_g,p.result,p.failure_category,p.notes FROM print_records p LEFT JOIN printers pr ON pr.id=p.printer_id LEFT JOIN spools s ON s.id=p.spool_id ORDER BY p.id DESC LIMIT 12").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong><br><small>{}</small></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} · {}</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(1)?).trim().to_string(),
            esc(&r.get::<_, String>(2)?), esc(&r.get::<_, String>(3)?),
            r.get::<_, Option<f64>>(4)?.map(|v|format!("{v} min")).unwrap_or_else(||"—".into()),
            format!("{} · est {} · actual {}", esc(&r.get::<_, String>(5)?),
                r.get::<_, Option<f64>>(6)?.map(|v|format!("{v} g")).unwrap_or_else(||"—".into()),
                r.get::<_, Option<f64>>(7)?.map(|v|format!("{v} g")).unwrap_or_else(||"—".into())),
            esc(&r.get::<_, String>(8)?), esc(&r.get::<_, String>(9)?), esc(&r.get::<_, String>(10)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let material_options = MATERIALS
        .iter()
        .map(|m| {
            format!(
                "<option{}>{m}</option>",
                if m == &search.material {
                    " selected"
                } else {
                    ""
                }
            )
        })
        .collect::<String>();
    let list: String = if filaments.is_empty() {
        "<div class=\"empty\"><div>✦</div><h3>No filaments found</h3><p>Try a different search or add your first filament.</p></div>".into()
    } else {
        filaments.iter().map(row).collect()
    };
    let filament_options: String = c
        .prepare("SELECT id,name FROM filaments WHERE archived=0 ORDER BY name")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(format!(
                "<option value={}>{}</option>",
                r.get::<_, i64>(0)?,
                esc(&r.get::<_, String>(1)?)
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>())
        .map_err(db_err)?;
    let printer_options: String = c
        .prepare("SELECT id,name FROM printers ORDER BY name")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(format!(
                "<option value={}>{}</option>",
                r.get::<_, i64>(0)?,
                esc(&r.get::<_, String>(1)?)
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>())
        .map_err(db_err)?;
    let spool_options: String = c
        .prepare("SELECT id,name FROM spools ORDER BY name")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(format!(
                "<option value={}>{}</option>",
                r.get::<_, i64>(0)?,
                esc(&r.get::<_, String>(1)?)
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>())
        .map_err(db_err)?;
    let profile_options: String = c
        .prepare("SELECT id,name FROM profiles ORDER BY name")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(format!(
                "<option value={}>{}</option>",
                r.get::<_, i64>(0)?,
                esc(&r.get::<_, String>(1)?)
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>())
        .map_err(db_err)?;
    let inventory = c.prepare("SELECT s.name,f.brand,f.name,s.remaining_weight_g,s.initial_weight_g,s.status,s.storage_location,s.label_id FROM spools s JOIN (SELECT f.id,b.name AS brand,f.name FROM filaments f JOIN brands b ON b.id=f.brand_id) f ON f.id=s.filament_id ORDER BY s.status,s.remaining_weight_g").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong><br><small>{} · {}</small></td><td>{} / {} g</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(1)?), esc(&r.get::<_, String>(2)?),
            r.get::<_, Option<f64>>(3)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()), r.get::<_, f64>(4)?,
            esc(&r.get::<_, String>(5)?), esc(&r.get::<_, String>(6)?), esc(&r.get::<_, String>(7)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let printers = c.prepare("SELECT name,manufacturer,model,hotend,extruder,nozzle_type,nozzle_diameter_mm,bed_surface FROM printers ORDER BY name").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong><br><small>{}</small></td><td>{}</td><td>{} · {} · {}</td><td>{} mm · {}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(1)?), esc(&r.get::<_, String>(2)?),
            esc(&r.get::<_, String>(3)?), esc(&r.get::<_, String>(4)?), esc(&r.get::<_, String>(5)?),
            r.get::<_, Option<f64>>(6)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()), esc(&r.get::<_, String>(7)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let profiles = c.prepare("SELECT p.name,f.name,p.nozzle_c,p.bed_c,p.fan_percent,p.speed_mm_s,p.notes FROM profiles p JOIN filaments f ON f.id=p.filament_id ORDER BY p.id DESC LIMIT 8").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong><br><small>{}</small></td><td>{} °C</td><td>{} °C</td><td>{}%</td><td>{} mm/s</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(1)?), r.get::<_, Option<f64>>(2)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()),
            r.get::<_, Option<f64>>(3)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()), r.get::<_, Option<f64>>(4)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()),
            r.get::<_, Option<f64>>(5)?.map(|v|v.to_string()).unwrap_or_else(||"—".into()), esc(&r.get::<_, String>(6)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let drying = c.prepare("SELECT f.name,d.dried_at,d.temperature_c,d.hours,d.notes FROM drying d JOIN filaments f ON f.id=d.filament_id ORDER BY d.id DESC LIMIT 8").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong></td><td>{} °C</td><td>{} h</td><td>{}</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), r.get::<_, f64>(2)?, r.get::<_, f64>(3)?, esc(&r.get::<_, String>(4)?), esc(&r.get::<_, String>(1)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let tests = c.prepare("SELECT f.name,t.tested_at,t.result,t.nozzle_c,t.bed_c,t.speed_mm_s,t.notes FROM test_results t JOIN filaments f ON f.id=t.filament_id ORDER BY t.id DESC LIMIT 8").map_err(db_err)?
        .query_map([], |r| Ok(format!("<tr><td><strong>{}</strong></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&r.get::<_, String>(0)?), esc(&r.get::<_, String>(2)?), r.get::<_, Option<f64>>(3)?.map(|v|format!("{v} °C")).unwrap_or_else(||"—".into()),
            r.get::<_, Option<f64>>(4)?.map(|v|format!("{v} °C")).unwrap_or_else(||"—".into()), r.get::<_, Option<f64>>(5)?.map(|v|format!("{v} mm/s")).unwrap_or_else(||"—".into()), esc(&r.get::<_, String>(6)?))))
        .and_then(|rows| rows.collect::<rusqlite::Result<String>>()).map_err(db_err)?;
    let records = |rows: String, empty: &str| {
        if rows.is_empty() {
            format!("<tr><td colspan=\"6\" class=\"muted\">{empty}</td></tr>")
        } else {
            rows
        }
    };
    let counts = (
        c.query_row("SELECT COUNT(*) FROM filaments WHERE archived=0", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0),
        c.query_row("SELECT COUNT(*) FROM filaments WHERE archived=1", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0),
        c.query_row(
            "SELECT COUNT(*) FROM spools WHERE remaining_weight_g IS NOT NULL AND remaining_weight_g<=250",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0),
    );
    let html = include_str!("page.html")
        .replace("{brands}", &brands)
        .replace("{materials}", &material_options)
        .replace("{q}", &esc(&search.q))
        .replace("{list}", &list)
        .replace("{filament_options}", &filament_options)
        .replace("{printer_options}", &printer_options)
        .replace("{spool_options}", &spool_options)
        .replace("{profile_options}", &profile_options)
        .replace("{inventory}", &inventory)
        .replace("{printers}", &printers)
        .replace("{spool_events}", &spool_events)
        .replace("{print_history}", &print_history)
        .replace("{profiles}", &records(profiles, "No profiles saved yet."))
        .replace("{drying}", &records(drying, "No drying logs yet."))
        .replace("{tests}", &records(tests, "No print tests yet."))
        .replace("{active_count}", &counts.0.to_string())
        .replace("{archived_count}", &counts.1.to_string())
        .replace("{low_count}", &counts.2.to_string());
    Ok(Html(html))
}

async fn add_brand(State(db): State<Db>, Form(form): Form<NewBrand>) -> Result<Redirect, Fail> {
    let name = form.name.trim();
    if name.is_empty() {
        return Err(bad("Brand name is required."));
    }
    db.lock()
        .unwrap()
        .execute("INSERT INTO brands(name) VALUES(?1)", [name])
        .map_err(|_| bad("That brand already exists or could not be saved."))?;
    Ok(Redirect::to("/"))
}
async fn add_filament(State(db): State<Db>, Form(f): Form<FilamentForm>) -> Result<Redirect, Fail> {
    validate_filament(&f)?;
    let d = f
        .diameter_mm
        .parse::<f64>()
        .map_err(|_| bad("Choose a diameter."))?;
    let t = temps(&f.nozzle_min_c, &f.nozzle_max_c)?;
    db.lock().unwrap().execute("INSERT INTO filaments(brand_id,name,material,color,diameter_mm,nozzle_min_c,nozzle_max_c,source_url)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8)", params![f.brand_id,f.name.trim(),f.material,f.color.trim(),d,t.map(|x|x.0),t.map(|x|x.1),f.source_url.trim()])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
fn validate_filament(f: &FilamentForm) -> Result<(), Fail> {
    if f.name.trim().is_empty() || f.color.trim().is_empty() {
        return Err(bad("Product name and color are required."));
    }
    if !MATERIALS.contains(&f.material.as_str()) {
        return Err(bad("Choose a listed material."));
    }
    let d = f
        .diameter_mm
        .parse::<f64>()
        .map_err(|_| bad("Choose a diameter."))?;
    if d != 1.75 && d != 2.85 {
        return Err(bad("Diameter must be 1.75 or 2.85 mm."));
    }
    let url = f.source_url.trim();
    if !url.is_empty() && !url.starts_with("https://") {
        return Err(bad("The source link must start with https://."));
    }
    Ok(())
}
async fn edit_filament(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Form(f): Form<FilamentForm>,
) -> Result<Redirect, Fail> {
    validate_filament(&f)?;
    let d = f.diameter_mm.parse::<f64>().unwrap();
    let t = temps(&f.nozzle_min_c, &f.nozzle_max_c)?;
    let c = db.lock().unwrap();
    let brand_id = c
        .query_row("SELECT brand_id FROM filaments WHERE id=?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(db_err)?;
    c.execute("UPDATE filaments SET name=?1,material=?2,color=?3,diameter_mm=?4,nozzle_min_c=?5,nozzle_max_c=?6,source_url=?7 WHERE id=?8",
        params![f.name.trim(),f.material,f.color.trim(),d,t.map(|x|x.0),t.map(|x|x.1),f.source_url.trim(),id]).map_err(db_err)?;
    let _ = brand_id;
    Ok(Redirect::to("/"))
}
async fn set_archive(State(db): State<Db>, Path(id): Path<i64>) -> Result<Redirect, Fail> {
    db.lock()
        .unwrap()
        .execute("UPDATE filaments SET archived=1 WHERE id=?1", [id])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn restore(State(db): State<Db>, Path(id): Path<i64>) -> Result<Redirect, Fail> {
    db.lock()
        .unwrap()
        .execute("UPDATE filaments SET archived=0 WHERE id=?1", [id])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn delete_filament(State(db): State<Db>, Path(id): Path<i64>) -> Result<Redirect, Fail> {
    db.lock()
        .unwrap()
        .execute("DELETE FROM filaments WHERE id=?1", [id])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn add_profile(State(db): State<Db>, Form(f): Form<ProfileForm>) -> Result<Redirect, Fail> {
    if f.name.trim().is_empty() {
        return Err(bad("Profile name is required."));
    }
    db.lock().unwrap().execute("INSERT INTO profiles(filament_id,name,nozzle_c,bed_c,fan_percent,speed_mm_s,notes) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![f.filament_id,f.name.trim(),optional_number(&f.nozzle_c)?,optional_number(&f.bed_c)?,optional_number(&f.fan_percent)?,optional_number(&f.speed_mm_s)?,f.notes.trim()])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn add_drying(State(db): State<Db>, Form(f): Form<DryingForm>) -> Result<Redirect, Fail> {
    let temperature = required_number(&f.temperature_c, "Temperature")?;
    let hours = required_number(&f.hours, "Hours")?;
    if temperature < 20.0 || temperature > 120.0 || hours <= 0.0 {
        return Err(bad(
            "Enter a drying temperature of 20–120 °C and positive hours.",
        ));
    }
    db.lock().unwrap().execute("INSERT INTO drying(filament_id,dried_at,temperature_c,hours,notes) VALUES(?1,?2,?3,?4,?5)",
        params![f.filament_id,now(),temperature,hours,f.notes.trim()]).map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn add_test(State(db): State<Db>, Form(f): Form<TestForm>) -> Result<Redirect, Fail> {
    if f.result.trim().is_empty() {
        return Err(bad("Test result is required."));
    }
    db.lock().unwrap().execute("INSERT INTO test_results(filament_id,tested_at,nozzle_c,bed_c,speed_mm_s,result,notes) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![f.filament_id,now(),optional_number(&f.nozzle_c)?,optional_number(&f.bed_c)?,optional_number(&f.speed_mm_s)?,f.result.trim(),f.notes.trim()])
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}

async fn add_printer(State(db): State<Db>, Form(f): Form<PrinterForm>) -> Result<Redirect, Fail> {
    if f.name.trim().is_empty() || f.model.trim().is_empty() {
        return Err(bad("Printer name and model are required."));
    }
    db.lock()
        .unwrap()
        .execute(
            "INSERT INTO printers(name,manufacturer,model,revision,hotend,extruder,nozzle_type,nozzle_diameter_mm,bed_surface,firmware,firmware_version,notes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![f.name.trim(), f.manufacturer.trim(), f.model.trim(), f.revision.trim(), f.hotend.trim(), f.extruder.trim(),
                f.nozzle_type.trim(), optional_number(&f.nozzle_diameter_mm)?, f.bed_surface.trim(), f.firmware.trim(),
                f.firmware_version.trim(), f.notes.trim()],
        )
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}

async fn add_spool(State(db): State<Db>, Form(f): Form<SpoolForm>) -> Result<Redirect, Fail> {
    if f.name.trim().is_empty() {
        return Err(bad("Spool name is required."));
    }
    let initial = required_number(&f.initial_weight_g, "Initial weight")?;
    let remaining = if f.remaining_weight_g.trim().is_empty() {
        Some(initial)
    } else {
        optional_number(&f.remaining_weight_g)?
    };
    if initial <= 0.0 || remaining.unwrap_or(0.0) < 0.0 || remaining.unwrap_or(0.0) > initial {
        return Err(bad(
            "Remaining weight cannot be negative or exceed the initial weight.",
        ));
    }
    db.lock()
        .unwrap()
        .execute(
            "INSERT INTO spools(filament_id,name,purchase_date,purchase_price,currency,seller,lot_number,initial_weight_g,
             empty_spool_weight_g,remaining_weight_g,storage_location,opened_date,status,label_id,notes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![f.filament_id, f.name.trim(), f.purchase_date.trim(), optional_number(&f.purchase_price)?,
                f.currency.trim(), f.seller.trim(), f.lot_number.trim(), initial, optional_number(&f.empty_spool_weight_g)?,
                remaining, f.storage_location.trim(), f.opened_date.trim(), f.status.trim(), f.label_id.trim(), f.notes.trim()],
        )
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}

async fn add_print(State(db): State<Db>, Form(f): Form<PrintForm>) -> Result<Redirect, Fail> {
    if f.name.trim().is_empty() {
        return Err(bad("Print name is required."));
    }
    db.lock()
        .unwrap()
        .execute(
            "INSERT INTO print_records(name,printer_id,spool_id,profile_id,printed_at,duration_minutes,slicer,slicer_version,
             estimated_usage_g,actual_usage_g,result,failure_category,notes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![f.name.trim(), optional_id(&f.printer_id), optional_id(&f.spool_id), optional_id(&f.profile_id),
                now(), optional_number(&f.duration_minutes)?, f.slicer.trim(), f.slicer_version.trim(),
                optional_number(&f.estimated_usage_g)?, optional_number(&f.actual_usage_g)?, f.result.trim(),
                f.failure_category.trim(), f.notes.trim()],
        )
        .map_err(db_err)?;
    Ok(Redirect::to("/"))
}
async fn add_spool_event(
    State(db): State<Db>,
    Form(f): Form<SpoolEventForm>,
) -> Result<Redirect, Fail> {
    let allowed = [
        "Purchased",
        "Opened",
        "Weighed",
        "Loaded",
        "Unloaded",
        "Dried",
        "Moved",
        "Used",
        "Marked empty",
        "Discarded",
    ];
    if !allowed.contains(&f.event_type.as_str()) {
        return Err(bad("Choose a valid spool event."));
    }
    let value = optional_number(&f.value_g)?;
    let c = db.lock().unwrap();
    c.execute(
        "INSERT INTO spool_events(spool_id,event_type,recorded_at,value_g,notes) VALUES(?1,?2,?3,?4,?5)",
        params![f.spool_id, f.event_type, now(), value, f.notes.trim()],
    )
    .map_err(db_err)?;
    if f.event_type == "Weighed" {
        if let Some(weight) = value {
            c.execute(
                "UPDATE spools SET remaining_weight_g=?1 WHERE id=?2",
                params![weight, f.spool_id],
            )
            .map_err(db_err)?;
        }
    }
    Ok(Redirect::to("/"))
}
async fn export_json(State(db): State<Db>) -> Result<Response, Fail> {
    let c = db.lock().unwrap();
    let filaments = load(&c, "", "", true).map_err(db_err)?;
    let profiles = c
        .prepare(
            "SELECT id,filament_id,name,nozzle_c,bed_c,fan_percent,speed_mm_s,notes FROM profiles",
        )
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                filament_id: r.get(1)?,
                name: r.get(2)?,
                nozzle_c: r.get(3)?,
                bed_c: r.get(4)?,
                fan_percent: r.get(5)?,
                speed_mm_s: r.get(6)?,
                notes: r.get(7)?,
            })
        })
        .and_then(|rows| rows.collect())
        .map_err(db_err)?;
    let drying = c
        .prepare("SELECT id,filament_id,dried_at,temperature_c,hours,notes FROM drying")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(Drying {
                id: r.get(0)?,
                filament_id: r.get(1)?,
                dried_at: r.get(2)?,
                temperature_c: r.get(3)?,
                hours: r.get(4)?,
                notes: r.get(5)?,
            })
        })
        .and_then(|rows| rows.collect())
        .map_err(db_err)?;
    let test_results = c.prepare("SELECT id,filament_id,tested_at,nozzle_c,bed_c,speed_mm_s,result,notes FROM test_results").map_err(db_err)?
        .query_map([], |r| Ok(TestResult { id:r.get(0)?,filament_id:r.get(1)?,tested_at:r.get(2)?,nozzle_c:r.get(3)?,bed_c:r.get(4)?,speed_mm_s:r.get(5)?,result:r.get(6)?,notes:r.get(7)? })).and_then(|rows| rows.collect()).map_err(db_err)?;
    let printers = c.prepare("SELECT id,name,manufacturer,model,revision,hotend,extruder,nozzle_type,nozzle_diameter_mm,bed_surface,firmware,firmware_version,notes FROM printers").map_err(db_err)?
        .query_map([], |r| Ok(Printer { id:r.get(0)?,name:r.get(1)?,manufacturer:r.get(2)?,model:r.get(3)?,revision:r.get(4)?,hotend:r.get(5)?,extruder:r.get(6)?,nozzle_type:r.get(7)?,nozzle_diameter_mm:r.get(8)?,bed_surface:r.get(9)?,firmware:r.get(10)?,firmware_version:r.get(11)?,notes:r.get(12)? })).and_then(|rows| rows.collect()).map_err(db_err)?;
    let spools = c.prepare("SELECT id,filament_id,name,purchase_date,purchase_price,currency,seller,lot_number,initial_weight_g,empty_spool_weight_g,remaining_weight_g,storage_location,opened_date,status,label_id,notes FROM spools").map_err(db_err)?
        .query_map([], |r| Ok(Spool { id:r.get(0)?,filament_id:r.get(1)?,name:r.get(2)?,purchase_date:r.get(3)?,purchase_price:r.get(4)?,currency:r.get(5)?,seller:r.get(6)?,lot_number:r.get(7)?,initial_weight_g:r.get(8)?,empty_spool_weight_g:r.get(9)?,remaining_weight_g:r.get(10)?,storage_location:r.get(11)?,opened_date:r.get(12)?,status:r.get(13)?,label_id:r.get(14)?,notes:r.get(15)? })).and_then(|rows| rows.collect()).map_err(db_err)?;
    let spool_events = c
        .prepare("SELECT id,spool_id,event_type,recorded_at,value_g,notes FROM spool_events")
        .map_err(db_err)?
        .query_map([], |r| {
            Ok(SpoolEvent {
                id: r.get(0)?,
                spool_id: r.get(1)?,
                event_type: r.get(2)?,
                recorded_at: r.get(3)?,
                value_g: r.get(4)?,
                notes: r.get(5)?,
            })
        })
        .and_then(|rows| rows.collect())
        .map_err(db_err)?;
    let print_records = c.prepare("SELECT id,name,printer_id,spool_id,profile_id,printed_at,duration_minutes,slicer,slicer_version,estimated_usage_g,actual_usage_g,result,failure_category,notes FROM print_records").map_err(db_err)?
        .query_map([], |r| Ok(PrintRecord { id:r.get(0)?,name:r.get(1)?,printer_id:r.get(2)?,spool_id:r.get(3)?,profile_id:r.get(4)?,printed_at:r.get(5)?,duration_minutes:r.get(6)?,slicer:r.get(7)?,slicer_version:r.get(8)?,estimated_usage_g:r.get(9)?,actual_usage_g:r.get(10)?,result:r.get(11)?,failure_category:r.get(12)?,notes:r.get(13)? })).and_then(|rows| rows.collect()).map_err(db_err)?;
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=filamentbro.json",
        )],
        Json(ExportData {
            format: "filamentbro",
            schema_version: 2,
            filaments,
            profiles,
            drying,
            test_results,
            printers,
            spools,
            spool_events,
            print_records,
        }),
    )
        .into_response())
}
async fn export_csv(State(db): State<Db>) -> Result<Response, Fail> {
    let c = db.lock().unwrap();
    let filaments = load(&c, "", "", true).map_err(db_err)?;
    let mut csv = String::from(
        "brand,name,material,color,diameter_mm,nozzle_min_c,nozzle_max_c,source_url,archived\n",
    );
    for f in filaments {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            csv_quote(&f.brand),
            csv_quote(&f.name),
            csv_quote(&f.material),
            csv_quote(&f.color),
            f.diameter_mm,
            f.nozzle_min_c.map(|v| v.to_string()).unwrap_or_default(),
            f.nozzle_max_c.map(|v| v.to_string()).unwrap_or_default(),
            csv_quote(&f.source_url),
            f.archived
        ));
    }
    Ok((
        [
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=filamentbro.csv",
            ),
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
        ],
        csv,
    )
        .into_response())
}
fn csv_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}
async fn import_json(State(db): State<Db>, Form(f): Form<ImportForm>) -> Result<Redirect, Fail> {
    let data: serde_json::Value =
        serde_json::from_str(&f.json).map_err(|_| bad("That is not valid JSON."))?;
    let items = data
        .get("filaments")
        .and_then(|v| v.as_array())
        .ok_or_else(|| bad("JSON must contain a filaments array."))?;
    let c = db.lock().unwrap();
    let mut imported = 0;
    for item in items {
        let brand = item["brand"].as_str().unwrap_or("").trim();
        let name = item["name"].as_str().unwrap_or("").trim();
        if brand.is_empty() || name.is_empty() {
            continue;
        }
        c.execute("INSERT OR IGNORE INTO brands(name) VALUES(?1)", [brand])
            .map_err(db_err)?;
        let brand_id = c
            .query_row("SELECT id FROM brands WHERE name=?1", [brand], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(db_err)?;
        let diameter = item["diameter_mm"].as_f64().unwrap_or(1.75);
        let min = item["nozzle_min_c"].as_f64();
        let max = item["nozzle_max_c"].as_f64();
        c.execute("INSERT INTO filaments(brand_id,name,material,color,diameter_mm,nozzle_min_c,nozzle_max_c,source_url)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![brand_id,name,item["material"].as_str().unwrap_or("PLA"),item["color"].as_str().unwrap_or(""),diameter,min,max,item["source_url"].as_str().unwrap_or("")]).map_err(db_err)?;
        imported += 1;
    }
    let _ = imported;
    Ok(Redirect::to("/"))
}

fn allowed(req: &Request) -> bool {
    let h = |n| {
        req.headers()
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let (host, origin) = (h(header::HOST), h(header::ORIGIN));
    (host == "127.0.0.1:3000" || host == "localhost:3000")
        && (req.method() != Method::POST || origin.is_empty() || origin == format!("http://{host}"))
}
async fn local_only(req: Request, next: Next) -> Response {
    if !allowed(&req) {
        StatusCode::FORBIDDEN.into_response()
    } else {
        next.run(req).await
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let c = Connection::open("filamentbro.db")?;
    c.execute_batch("PRAGMA foreign_keys=ON;")?;
    initialize(&c)?;
    let app = Router::new()
        .route("/", get(home))
        .route("/brands", post(add_brand))
        .route("/filaments", post(add_filament))
        .route("/filaments/{id}", post(edit_filament))
        .route("/filaments/{id}/archive", post(set_archive))
        .route("/filaments/{id}/restore", post(restore))
        .route("/filaments/{id}/delete", post(delete_filament))
        .route("/profiles", post(add_profile))
        .route("/drying", post(add_drying))
        .route("/tests", post(add_test))
        .route("/printers", post(add_printer))
        .route("/spools", post(add_spool))
        .route("/spool-events", post(add_spool_event))
        .route("/prints", post(add_print))
        .route("/import", post(import_json))
        .route("/export.json", get(export_json))
        .route("/export.csv", get(export_csv))
        .route("/api/v1/health", get(|| async { "ok" }))
        .layer(middleware::from_fn(local_only))
        .with_state(Arc::new(Mutex::new(c)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("FilamentBro: http://127.0.0.1:3000");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temperature_rules() {
        assert!(temps("", "").unwrap().is_none());
        assert!(temps("200", "220").unwrap().is_some());
        assert!(temps("220", "200").is_err());
        assert!(temps("200", "").is_err());
    }
}
