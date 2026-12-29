//! Notes in one SQLite file, which `scripts/sable-feedback` and any other reader share with the app.
use super::{Moment, Note, Place, Scope};
use rusqlite::{Connection, OpenFlags, Row, Transaction, TransactionBehavior, params};
use std::{
    fs::{self, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

const FILE: &str = "feedback.db";
const SCHEMA: &str = include_str!("schema.sql");
const VERSION: i64 = 1;
const WAIT: Duration = Duration::from_secs(2);

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct Store {
    pub(super) dir: PathBuf,
}

impl Store {
    /// The open notes on this view, the oldest first, and how many more cannot be read.
    pub(super) fn open_notes(&self, app: &str, scope: &Scope) -> Result<(Vec<Note>, usize)> {
        // Looking at a view without notes leaves nothing behind.
        if !self.dir.join(FILE).exists() && notes_in_files(&self.dir).is_empty() {
            return Ok((Vec::new(), 0));
        }
        let db = self.connect()?;
        let mut find = db.prepare(
            "SELECT id, app, screen, view, subject, overlay, text, target, place FROM note
             WHERE resolved_at IS NULL AND app = ?1 AND screen = ?2 AND view = ?3
               AND subject IS ?4 AND overlay IS ?5
             ORDER BY created_at, id",
        )?;
        let of_view = params![app, scope.screen, scope.view, scope.subject, scope.overlay];
        let rows = find.query_map(of_view, read_note)?;
        let (mut notes, mut unreadable) = (Vec::new(), 0);
        for row in rows {
            match row {
                Ok(note) => notes.push(note),
                Err(rusqlite::Error::FromSqlConversionFailure(..)) => unreadable += 1,
                Err(error) => return Err(error.into()),
            }
        }
        Ok((notes, unreadable))
    }

    pub(super) fn save(&self, note: &Note, moment: &Moment) -> Result<()> {
        let mut db = self.connect()?;
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        insert(&change, note, moment)?;
        Ok(change.commit()?)
    }

    fn connect(&self) -> Result<Connection> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        let path = self.dir.join(FILE);
        // SQLite gives its other files the permissions of this one.
        let made = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        if let Err(error) = made
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let mut db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(WAIT)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match change.pragma_query_value(None, "user_version", |row| row.get(0))? {
            0 => change.execute_batch(SCHEMA)?,
            VERSION => {}
            newer => return Err(format!("{FILE} has version {newer} of the notes").into()),
        }
        // An app from before the database can still be adding files.
        for (note, is_resolved) in notes_in_files(&self.dir) {
            if insert(&change, &note, &Moment::default())? && is_resolved {
                change.execute(
                    "UPDATE note SET resolved_at = created_at WHERE id = ?1",
                    [&note.id],
                )?;
            }
        }
        change.commit()?;
        Ok(db)
    }
}

/// Whether the note was not there before.
fn insert(change: &Transaction, note: &Note, moment: &Moment) -> Result<bool> {
    let picture = moment.picture.as_ref();
    let taken = picture.and_then(|(at, _)| at.duration_since(UNIX_EPOCH).ok());
    let added = change.execute(
        "INSERT OR IGNORE INTO note (id, created_at, app, app_version, screen, view, subject, overlay, text,
           target, target_kind, target_label, target_text, screen_text, place, state, actions, picture_at, picture)
         VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', ?2, 'unixepoch'), ?3, ?4, ?5, ?6, ?7, ?8, ?9,
           ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
           strftime('%Y-%m-%dT%H:%M:%fZ', ?18, 'unixepoch'), ?19)",
        params![
            note.id,
            note.seconds(),
            note.app,
            moment.app_version,
            note.scope.screen,
            note.scope.view,
            note.scope.subject,
            note.scope.overlay,
            note.text,
            note.target,
            moment.target_kind,
            moment.target_label,
            moment.target_text,
            moment.screen_text,
            serde_json::to_string(&note.place)?,
            moment.state.as_ref().map(ToString::to_string),
            moment.actions.as_ref().map(ToString::to_string),
            taken.map(|taken| taken.as_secs_f64()),
            picture.map(|(_, png)| png),
        ],
    )?;
    Ok(added > 0)
}

fn read_note(row: &Row) -> rusqlite::Result<Note> {
    let place: String = row.get(8)?;
    let place: Place = serde_json::from_str(&place).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(8, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(Note {
        id: row.get(0)?,
        app: row.get(1)?,
        scope: Scope {
            screen: row.get(2)?,
            view: row.get(3)?,
            subject: row.get(4)?,
            overlay: row.get(5)?,
        },
        text: row.get(6)?,
        target: row.get(7)?,
        place,
    })
}

/// Notes from before the database, one JSON file each, and whether each is resolved.
fn notes_in_files(dir: &Path) -> Vec<(Note, bool)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let paths = entries.flatten().map(|entry| entry.path());
    paths
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| {
            let note: Note = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            (path.file_stem()? == note.id.as_str()).then_some(())?;
            Some((note, path.with_extension("resolved").exists()))
        })
        .collect()
}
