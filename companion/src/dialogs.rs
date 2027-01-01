//! What the dialogs show and what their answers mean. The `ui` module shows them.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{Error, NOT_FOUND, Result};
use crate::names::{self, Filter};
use crate::protocol::{Access, Confirm, Pick, Request, StartIn};
use crate::{NAME, gate, ui, write};

const ABORTED: Error = Error::new("AbortError", "The user closed the dialog.");
const FAILED: Error = Error::new("InvalidStateError", "The dialog can't be shown.");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickDialog {
    #[serde(skip)]
    pub save: bool,
    pub multiple: bool,
    pub filters: Vec<Filter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct Question {
    pub title: &'static str,
    pub message: String,
}

pub fn answer(request: Request) -> Result<Value> {
    match request {
        Request::PickOpen(options) => pick(false, &options),
        Request::PickSave(options) => pick(true, &options),
        Request::Confirm(confirm) => Ok(json!({ "allowed": ui::confirm(&question(&confirm))? })),
        _ => Err(FAILED),
    }
}

fn pick(save: bool, options: &Pick) -> Result<Value> {
    let dialog = PickDialog {
        save,
        multiple: !save && options.multiple,
        filters: names::filters(&options.types, options.exclude_accept_all_option),
        file_name: options
            .suggested_name
            .as_deref()
            .and_then(names::suggested_name),
        directory: options.start_in.as_ref().map(start).transpose()?.flatten(),
    };
    loop {
        let paths = ui::pick(&dialog).ok_or(ABORTED)?;
        match accept(save, &paths) {
            Err(error) if error == gate::REFUSED => ui::tell(
                true,
                "FS Access Polyfill can't open files in that folder. \
                 Choose a file in another folder.",
            ),
            other => return other,
        }
    }
}

/// Checks every picked path before it touches any of them.
fn accept(save: bool, paths: &[PathBuf]) -> Result<Value> {
    let real: Vec<PathBuf> = paths
        .iter()
        .map(|path| gate::check(path.to_str().ok_or(FAILED)?))
        .collect::<Result<_>>()?;
    for path in &real {
        if save {
            write::empty(path)?;
        } else if !path.is_file() {
            return Err(NOT_FOUND);
        }
    }
    let files: Vec<Value> = paths
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default();
            json!({ "path": path.to_string_lossy(), "name": name.to_string_lossy() })
        })
        .collect();
    Ok(json!({ "files": files }))
}

/// The folder that a dialog opens in. A folder that is gone is ignored.
fn start(start_in: &StartIn) -> Result<Option<PathBuf>> {
    let folder = match start_in {
        StartIn::Folder(name) => match name.as_str() {
            "desktop" => dirs::desktop_dir(),
            "documents" => dirs::document_dir(),
            "downloads" => dirs::download_dir(),
            "music" => dirs::audio_dir(),
            "pictures" => dirs::picture_dir(),
            "videos" => dirs::video_dir(),
            _ => None,
        },
        StartIn::Path { path } => {
            let real = gate::check(path)?;
            let given = Path::new(path).components().collect::<PathBuf>();
            match real.is_dir() {
                true => Some(given),
                false => given.parent().map(Path::to_path_buf),
            }
        }
    };
    Ok(folder.filter(|folder| folder.is_dir()))
}

fn question(confirm: &Confirm) -> Question {
    let origin = names::shorten(&confirm.origin, 100);
    let name = names::shorten(&confirm.name, 80);
    let message = match confirm.mode {
        Access::Read => format!("Let {origin} open {name}?"),
        Access::Readwrite => format!("Let {origin} save changes to {name}?"),
    };
    Question {
        title: NAME,
        message,
    }
}
